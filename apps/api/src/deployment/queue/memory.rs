use crate::{
    servers::{freebsd, runtime::ServerRuntime},
    state::state::SharedState,
};
use std::{
    collections::HashMap,
    ffi::OsString,
    sync::{Arc, Weak},
    time::{Duration, Instant},
};

const MIB: usize = 1024 * 1024;
const GIB: usize = 1024 * MIB;

#[derive(Debug, Clone, Copy, PartialEq)]
struct Budget {
    ram: usize,
    swap: usize,
}

impl Budget {
    fn parse(info: &str) -> Option<Self> {
        let (ram, total) = crate::deployment::default_build_memory(info)?;
        let stalled = info
            .lines()
            .find_map(|line| {
                line.strip_prefix("full avg10=")?
                    .split_whitespace()
                    .next()?
                    .parse::<f64>()
                    .ok()
            })
            .unwrap_or_default();
        Some(Self {
            ram: if stalled >= 10.0 { 0 } else { ram },
            swap: total - ram,
        })
    }

    fn min(self, other: Self) -> Self {
        Self {
            ram: self.ram.min(other.ram),
            swap: self.swap.min(other.swap),
        }
    }
}

pub(in crate::deployment) async fn read(runtime: Option<&ServerRuntime>) -> Option<String> {
    let Some(runtime @ ServerRuntime::Ssh { .. }) = runtime else {
        let mut info = freebsd::local_meminfo().await?;
        if let Ok(pressure) = tokio::fs::read_to_string("/proc/pressure/memory").await {
            info.push_str(&pressure);
        }
        return Some(info);
    };
    let script = if runtime.is_freebsd() {
        freebsd::MEMINFO_SCRIPT
    } else {
        "cat /proc/meminfo; cat /proc/pressure/memory 2>/dev/null || true"
    };
    let output = runtime
        .remote_command(&["sh", "-c", script].map(OsString::from))
        .await
        .ok()?
        .stdout;
    if runtime.is_freebsd() {
        freebsd::meminfo_from_sysctl(&output)
    } else {
        Some(output)
    }
}

#[derive(Debug)]
pub(super) struct Reservation {
    hosts: HashMap<String, Budget>,
    limit: Budget,
}

#[derive(Default)]
pub(in crate::deployment) struct Pool {
    samples: HashMap<String, (Instant, Option<Budget>)>,
    active: HashMap<String, Weak<Reservation>>,
    pub(super) waiting: HashMap<String, Instant>,
}

impl Pool {
    pub(in crate::deployment) fn limits(&self, run: &str) -> Option<(usize, usize)> {
        let limit = self.active.get(run)?.upgrade()?.limit;
        Some((limit.ram, limit.ram.saturating_add(limit.swap)))
    }

    pub(super) async fn sample(state: &SharedState, host: &str) {
        if state
            .queue_runtime
            .memory
            .lock()
            .unwrap()
            .samples
            .get(host)
            .is_some_and(|(at, _)| at.elapsed() < Duration::from_secs(3))
        {
            return;
        }
        let sample = tokio::time::timeout(Duration::from_secs(3), async {
            let runtime = ServerRuntime::for_server(state, host).await.ok()?;
            Budget::parse(&read(Some(&runtime)).await?)
        })
        .await
        .ok()
        .flatten();
        state
            .queue_runtime
            .memory
            .lock()
            .unwrap()
            .samples
            .insert(host.to_owned(), (Instant::now(), sample));
    }

    #[cfg(test)]
    pub(super) fn seed(&mut self, host: &str, gib: usize) {
        self.samples.insert(
            host.into(),
            (
                Instant::now(),
                Some(Budget {
                    ram: gib * GIB,
                    swap: GIB,
                }),
            ),
        );
    }

    pub(super) fn in_use(&self, hosts: &[String]) -> bool {
        self.active
            .values()
            .filter_map(Weak::upgrade)
            .any(|r| hosts.iter().any(|host| r.hosts.contains_key(host)))
    }

    pub(super) fn reserve(
        &mut self,
        run: &str,
        hosts: &[String],
        ram_mib: Option<i64>,
        swap_mib: Option<i64>,
        slots: usize,
        railpack: bool,
    ) -> Option<Arc<Reservation>> {
        self.active.retain(|_, r| r.strong_count() > 0);
        if self.active.contains_key(run) || hosts.is_empty() {
            return None;
        }
        // Leave small Docker builds alone; Railpack also runs BuildKit inside the limit.
        let minimum = if railpack { 1536 * MIB } else { 512 * MIB };
        let requested = ram_mib.map(|ram| Budget {
            ram: (ram as usize).saturating_mul(MIB),
            swap: (swap_mib.unwrap_or_default() as usize).saturating_mul(MIB),
        });
        let mut reservation = Reservation {
            hosts: HashMap::new(),
            limit: Budget {
                ram: usize::MAX,
                swap: usize::MAX,
            },
        };
        for host in hosts {
            let sample = self.samples.get(host)?.1;
            // With no telemetry, serialize builds on this host and cap automatic builds.
            let current = sample.unwrap_or(requested.unwrap_or(Budget {
                ram: GIB.max(minimum),
                swap: 0,
            }));
            let mut baseline = current;
            let mut used = Budget { ram: 0, swap: 0 };
            for previous in self.active.values().filter_map(Weak::upgrade) {
                if let Some(first) = previous.hosts.get(host) {
                    sample?;
                    baseline = *first;
                    used.ram += previous.limit.ram;
                    used.swap += previous.limit.swap;
                }
            }
            // The live reading may already reflect part of the reserved memory.
            let free = current.min(Budget {
                ram: baseline.ram.saturating_sub(used.ram),
                swap: baseline.swap.saturating_sub(used.swap),
            });
            let limit = requested.unwrap_or(Budget {
                ram: (baseline.ram / slots).max(GIB.max(minimum)).min(free.ram),
                swap: (baseline.swap / slots).min(free.swap),
            });
            if limit.ram > free.ram
                || limit.swap > free.swap
                || (requested.is_none() && limit.ram < minimum)
            {
                return None;
            }
            reservation.hosts.insert(host.clone(), baseline);
            reservation.limit = reservation.limit.min(limit);
        }
        let reservation = Arc::new(reservation);
        self.active.insert(run.into(), Arc::downgrade(&reservation));
        Some(reservation)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shares_reservations_across_replicas_and_releases_on_drop() {
        let mut pool = Pool::default();
        pool.seed("a", 4);
        pool.seed("b", 2);
        let one = pool
            .reserve("1", &["a".into(), "b".into()], None, None, 2, false)
            .unwrap();
        assert_eq!(pool.limits("1"), Some((GIB, GIB + GIB / 2)));
        pool.seed("b", 1);
        let two = pool
            .reserve("2", &["b".into()], Some(1024), Some(512), 2, false)
            .unwrap();
        assert!(
            pool.reserve("3", &["b".into()], None, None, 2, false)
                .is_none()
        );
        assert!(
            pool.reserve("4", &["a".into()], Some(3072), None, 2, false)
                .is_some()
        );
        drop((one, two));
        assert_eq!(pool.limits("1"), None);
        assert!(
            pool.reserve("5", &["b".into()], None, None, 2, false)
                .is_some()
        );
    }

    #[test]
    fn railpack_waits_for_headroom_but_respects_explicit_limits() {
        let mut pool = Pool::default();
        let hosts = ["a".into()];
        pool.seed("a", 1);
        assert!(pool.reserve("1", &hosts, None, None, 4, true).is_none());
        assert!(
            pool.reserve("2", &hosts, Some(768), None, 4, true)
                .is_some()
        );
        pool.seed("a", 2);
        let _held = pool.reserve("3", &hosts, None, None, 4, true).unwrap();
        assert_eq!(pool.limits("3").unwrap().0, 1536 * MIB);
        assert!(pool.reserve("4", &hosts, None, None, 4, true).is_none());
    }

    #[test]
    fn pressure_blocks_even_when_available_is_high() {
        let sample =
            Budget::parse("MemAvailable: 8388608 kB\nfull avg10=11.02 avg60=2.00\n").unwrap();
        assert_eq!(sample.ram, 0);
    }
}
