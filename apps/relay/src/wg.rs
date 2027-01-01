use super::*;
use anyhow::{bail, ensure};
use boringtun::{
    noise::{Tunn, TunnResult},
    x25519::{PublicKey, StaticSecret},
};
use etherparse::{PacketBuilder, SlicedPacket, TransportSlice};
use tokio::net::UdpSocket;

pub struct Peer {
    tunnel: Tunn,
    socket: UdpSocket,
    local: u8,
    endpoint: Option<std::net::SocketAddr>,
}

impl Peer {
    pub fn new(
        socket: UdpSocket,
        key: StaticSecret,
        remote: PublicKey,
        endpoint: Option<std::net::SocketAddr>,
    ) -> Self {
        Self {
            socket,
            local: if endpoint.is_some() { 2 } else { 1 },
            endpoint,
            tunnel: Tunn::new(key, remote, None, None, 1, None),
        }
    }
    pub async fn tick(&mut self) -> Result<()> {
        let mut out = [0; 4096];
        if let Some(addr) = self.endpoint
            && let TunnResult::WriteToNetwork(buf) = self.tunnel.update_timers(&mut out)
        {
            self.socket.send_to(buf, addr).await?;
        }
        Ok(())
    }
}
#[cfg(test)]
pub async fn pair() -> Result<(Peer, Peer)> {
    let a = UdpSocket::bind("127.0.0.1:0").await?;
    let b = UdpSocket::bind("127.0.0.1:0").await?;
    let endpoint = b.local_addr()?;
    let x = StaticSecret::random_from_rng(rand_core::OsRng);
    let y = StaticSecret::random_from_rng(rand_core::OsRng);
    let px = PublicKey::from(&x);
    let py = PublicKey::from(&y);
    let mut a = Peer::new(a, x, py, Some(endpoint));
    let mut b = Peer::new(b, y, px, None);
    // Drive both halves of the initial handshake before measuring application data.
    tokio::time::timeout(std::time::Duration::from_secs(3), async {
        let (first, second) = tokio::join!(
            async {
                a.send(b"ping").await?;
                a.recv().await
            },
            async {
                ensure!(b.recv().await? == "ping");
                b.send(b"pong").await
            }
        );
        second?;
        ensure!(first? == "pong");
        Ok::<_, anyhow::Error>(())
    })
    .await??;
    Ok((a, b))
}
fn ip(n: u8) -> [u8; 4] {
    [10, 0, 0, n]
}
impl Datagram for Peer {
    async fn send(&mut self, data: &[u8]) -> Result<()> {
        ensure!(data.len() <= MAX);
        let mut packet = [0; MAX + 28];
        let mut dst = &mut packet[..];
        PacketBuilder::ipv4(ip(self.local), ip(3 - self.local), 64)
            .udp(9000, 9000)
            .write(&mut dst, data)?;
        let mut out = [0; 2048];
        let TunnResult::WriteToNetwork(buf) = self
            .tunnel
            .encapsulate(&packet[..28 + data.len()], &mut out)
        else {
            bail!("encapsulation")
        };
        if let Some(addr) = self.endpoint {
            self.socket.send_to(buf, addr).await?;
        }
        Ok(())
    }
    async fn recv(&mut self) -> Result<Bytes> {
        let mut input = [0; 2048];
        let mut out = [0; 4096];
        loop {
            let (n, from) = self.socket.recv_from(&mut input).await?;
            if n == 0 || (self.local == 2 && Some(from) != self.endpoint) {
                continue;
            }
            let mut src = &input[..n];
            loop {
                match self.tunnel.decapsulate(Some(from.ip()), src, &mut out) {
                    TunnResult::Done => break,
                    TunnResult::WriteToNetwork(buf) => {
                        self.socket.send_to(buf, from).await?;
                        src = &[];
                    }
                    TunnResult::WriteToTunnelV4(buf, addr) => {
                        ensure!(
                            addr.octets() == ip(3 - self.local)
                                && buf.get(16..20) == Some(ip(self.local).as_slice())
                        );
                        let Some(TransportSlice::Udp(udp)) = SlicedPacket::from_ip(buf)?.transport
                        else {
                            bail!("expected UDP")
                        };
                        ensure!(
                            udp.source_port() == 9000
                                && udp.destination_port() == 9000
                                && udp.payload().len() <= MAX
                        );
                        self.endpoint = Some(from);
                        return Ok(Bytes::copy_from_slice(udp.payload()));
                    }
                    _ => break,
                }
            }
        }
    }
}
#[tokio::test]
async fn roundtrip() -> Result<()> {
    let (a, b) = pair().await?;
    contract(a, b).await
}
