use std::{
    collections::HashMap,
    net::SocketAddr,
    time::{Duration, Instant},
};

// One table per service and tunnel. Never reuse IDs within a tunnel.
#[derive(Default)]
pub struct Sessions {
    clients: HashMap<SocketAddr, (u64, Instant)>,
    routes: HashMap<u64, SocketAddr>,
    last: u64,
}
pub const TTL: Duration = Duration::from_secs(60);
pub const LIMIT: usize = 256;
impl Sessions {
    pub fn open(&mut self, client: SocketAddr, now: Instant) -> Option<u64> {
        if let Some((id, seen)) = self.clients.get_mut(&client)
            && now.duration_since(*seen) < TTL
        {
            *seen = now;
            return Some(*id);
        }
        self.clients.retain(|_, (id, seen)| {
            if now.duration_since(*seen) < TTL {
                return true;
            }
            self.routes.remove(id);
            false
        });
        if self.clients.len() >= LIMIT {
            return None;
        }
        self.last = self.last.checked_add(1)?;
        self.routes.insert(self.last, client);
        self.clients.insert(client, (self.last, now));
        Some(self.last)
    }
    pub fn route(&self, id: u64, now: Instant) -> Option<SocketAddr> {
        let addr = self.routes.get(&id)?;
        let (_, seen) = self.clients.get(addr)?;
        (now.duration_since(*seen) < TTL).then_some(*addr)
    }
}
#[test]
fn expiry_and_capacity() {
    let mut s = Sessions::default();
    let now = Instant::now();
    let addr = |port| SocketAddr::from(([127, 0, 0, 1], port));
    for i in 1..=LIMIT {
        assert!(s.open(addr(i as u16), now).is_some())
    }
    assert_eq!(s.open(addr(999), now), None);
    assert_eq!(s.open(addr(1), now), Some(1));
    assert_eq!(s.route(1, now), Some(addr(1)));
    assert_eq!(s.route(1, now + TTL), None);
    let fresh = s.open(addr(1), now + TTL).unwrap();
    assert_ne!(fresh, 1);
    assert_eq!(s.route(1, now + TTL), None);
}
