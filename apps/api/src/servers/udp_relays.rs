//! One supervised process pair per explicitly configured private server.
use super::{
    relay_grants::{Grant, parse, running_server},
    repository, setup,
    ssh::SshExecutor,
};
use crate::{deployment::rollout, state::state::SharedState};
use std::{
    collections::{BTreeMap, HashSet},
    net::SocketAddrV4,
    process::Stdio,
    sync::{LazyLock, Mutex},
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::Command,
    time::{sleep, timeout},
};

struct Tunnel {
    server: String,
    endpoint: SocketAddrV4,
    grants: BTreeMap<u16, Grant>,
}
fn config(value: &str) -> Option<Vec<Tunnel>> {
    let mut servers = HashSet::new();
    let mut ports = HashSet::new();
    let mut tunnels = vec![];
    for group in value.split(';') {
        let (head, rules) = group.split_once('=')?;
        let (server, address) = head.split_once('@')?;
        let endpoint: SocketAddrV4 = address.parse().ok()?;
        let grants = parse(rules)?;
        if server.is_empty()
            || !servers.insert(server)
            || endpoint.ip().is_unspecified()
            || endpoint.ip().is_multicast()
            || endpoint.port() < 1024
            || !ports.insert(endpoint.port())
            || grants.len() > 64
            || grants.keys().any(|p| !ports.insert(*p))
        {
            return None;
        }
        tunnels.push(Tunnel {
            server: server.into(),
            endpoint,
            grants: grants.into_iter().collect(),
        });
    }
    Some(tunnels)
}
static ACTIVE: LazyLock<Mutex<HashSet<u16>>> = LazyLock::new(Default::default);
pub(super) fn status(app: &str) -> Vec<serde_json::Value> {
    let groups = RULES.get().and_then(|v| config(v)).unwrap_or_default();
    let active = ACTIVE.lock().unwrap();
    groups.into_iter().flat_map(|t|t.grants).filter(|(_,g)|g.app==app).map(|(port,g)|serde_json::json!({"protocol":"udp","port":port,"target":g.container,"service":g.service,"minimum":null,"status":if active.contains(&port){"listening"}else{"inactive"}})).collect()
}
fn published(output: &str) -> Option<u16> {
    output
        .trim()
        .strip_prefix("127.0.0.1:")?
        .parse()
        .ok()
        .filter(|p| *p >= 1024)
}
impl Tunnel {
    async fn resolve(
        &self,
        state: &SharedState,
    ) -> Option<(repository::ServerRecord, BTreeMap<u16, u16>)> {
        let server = repository::get(state, &self.server).await.ok()??;
        let server = repository::ensure_host_key_known_hosts(state, server)
            .await
            .ok()?;
        let mut mappings = BTreeMap::new();
        for (port, g) in &self.grants {
            if running_server(state, g).await.ok()?.as_deref() != Some(self.server.as_str()) {
                continue;
            }
            let runtime = rollout::active_runtime_name(state, &g.app).await.ok()?;
            let name = format!("{runtime}-{}", g.service);
            let target = format!("{}/udp", g.container);
            if let Ok(output) = setup::podman_command(&server, &["port", &name, &target]).await
                && let Some(remote) = published(&output)
            {
                mappings.insert(*port, remote);
            }
        }
        (!mappings.is_empty()).then_some((server, mappings))
    }
    async fn run(&self, state: &SharedState) -> Option<()> {
        let deadline = Duration::from_secs(30);
        let (server, ports) = timeout(deadline, self.resolve(state)).await.ok()??;
        let target = setup::target(&server).ok()?;
        let mut argv = vec![
            "litepod-relay".into(),
            "agent".into(),
            self.endpoint.to_string().into(),
        ];
        argv.extend(
            ports
                .values()
                .map(|p| std::ffi::OsString::from(p.to_string())),
        );
        let mut ssh = timeout(
            deadline,
            SshExecutor::spawn_stream(
                &target,
                server.private_key_encrypted.as_deref()?,
                server.host_key_fingerprint.as_deref()?,
                server.host_key_known_hosts.as_deref(),
                &argv,
                true,
            ),
        )
        .await
        .ok()?
        .ok()?;
        let mut local = Command::new("litepod-relay")
            .arg("panel")
            .arg(format!("0.0.0.0:{}", self.endpoint.port()))
            .args(ports.keys().map(|p| format!("127.0.0.1:{p}")))
            .kill_on_drop(true)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .ok()?;
        let mut errors = ssh.take_stderr()?;
        let mut sink = tokio::io::sink();
        let drain = tokio::io::copy(&mut errors, &mut sink);
        tokio::pin!(drain);
        timeout(deadline, async {
            let mut a = [0; 32];
            let mut b = [0; 32];
            local.stdout.take()?.read_exact(&mut a).await.ok()?;
            ssh.take_stdout()?.read_exact(&mut b).await.ok()?;
            local.stdin.take()?.write_all(&b).await.ok()?;
            ssh.take_stdin()?.write_all(&a).await.ok()?;
            Some(())
        })
        .await
        .ok()??;
        let mut lines = BufReader::new(local.stderr.take()?).lines();
        loop {
            let check = sleep(deadline);
            tokio::pin!(check);
            loop {
                tokio::select! {
                _=&mut check=>break,
                _=ssh.wait()=>return None,
                _=local.wait()=>return None,
                _=&mut drain=>return None,
                line=lines.next_line()=>{if line.ok()??.contains(" active=true "){ACTIVE.lock().unwrap().extend(ports.keys().copied());}}
                }
            }
            let (current, next) = timeout(deadline, self.resolve(state)).await.ok()??;
            if next != ports
                || setup::target(&current).ok()? != target
                || current.private_key_encrypted != server.private_key_encrypted
                || current.host_key_fingerprint != server.host_key_fingerprint
                || current.host_key_known_hosts != server.host_key_known_hosts
            {
                return None;
            }
        }
    }
}
// Snapshot once so status reflects the running supervisor, not pending edits.
static RULES: std::sync::OnceLock<String> = std::sync::OnceLock::new();

fn startup_rules(explicit: Option<String>, stack: Option<&std::path::Path>) -> Option<String> {
    let raw = explicit.or_else(|| {
        let path = stack?.with_file_name("udp-relays.conf");
        match std::fs::read_to_string(path) {
            Ok(value) => Some(value),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => {
                tracing::warn!(error = %e, "Cannot read udp-relays.conf");
                None
            }
        }
    })?;
    (!raw.trim().is_empty()).then(|| raw.trim().to_owned())
}

pub(super) fn spawn(state: SharedState) {
    let Some(value) = startup_rules(
        std::env::var_os("LITEPOD_UDP_RELAYS").map(|v| v.to_string_lossy().into_owned()),
        state.stack_env_file.as_deref(),
    ) else {
        return;
    };
    let Some(groups) = config(&value) else {
        tracing::error!("Invalid UDP relay configuration");
        return;
    };
    if RULES.set(value).is_err() {
        return;
    };
    for group in groups {
        let state = state.clone();
        tokio::spawn(async move {
            let mut delay = 1u64;
            loop {
                let started = std::time::Instant::now();
                group.run(&state).await;
                ACTIVE
                    .lock()
                    .unwrap()
                    .retain(|p| !group.grants.contains_key(p));
                if started.elapsed().as_secs() > 60 {
                    delay = 1;
                }
                sleep(Duration::from_millis(
                    delay * 1000 + u64::from(rand::random::<u8>()),
                ))
                .await;
                delay = (delay * 2).min(30);
            }
        });
    }
}
#[test]
fn updater_stack_opt_in() {
    let dir = std::env::temp_dir().join(uuid::Uuid::now_v7().to_string());
    std::fs::create_dir(&dir).unwrap();
    let env = dir.join(".env");
    let file = dir.join("udp-relays.conf");
    let load = || startup_rules(None, Some(&env));
    assert_eq!(load(), None);
    let rule = "s@192.0.2.1:51821=9002:a:b:80";
    std::fs::write(&file, format!("{rule}\n")).unwrap();
    assert_eq!(load().as_deref(), Some(rule));
    assert!(config(&load().unwrap()).is_some());
    assert_eq!(startup_rules(Some(String::new()), Some(&env)), None);
    std::fs::write(&file, "invalid").unwrap();
    assert!(config(&load().unwrap()).is_none());
    std::fs::remove_file(file).unwrap();
    std::fs::remove_dir(dir).unwrap();
}

#[test]
fn ordered_unique_ports() {
    let rule = "s@192.0.2.1:51820=9002:a:b:80,9001:a:c:53";
    assert_eq!(
        config(rule).unwrap()[0]
            .grants
            .keys()
            .copied()
            .collect::<Vec<_>>(),
        [9001, 9002]
    );
    for bad in [
        rule.replace("9002", "51820"),
        rule.replace("9001", "53"),
        format!("{rule};{rule}"),
        rule.replace("192.0.2.1", "0.0.0.0"),
    ] {
        assert!(config(&bad).is_none());
    }
}
#[test]
fn only_private_udp() {
    assert_eq!(published("127.0.0.1:9900\n"), Some(9900));
    for bad in [
        "0.0.0.0:9900",
        "127.0.0.1:53",
        "127.0.0.1:9900\n0.0.0.0:9900",
    ] {
        assert_eq!(published(bad), None);
    }
}
