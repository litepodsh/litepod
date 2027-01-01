mod runtime;
pub use runtime::{agent, panel};
#[cfg(test)]
mod measure;
#[cfg(test)]
mod quic;
#[cfg(test)]
mod relay;
mod sessions;
mod wg;
use anyhow::Result;
use bytes::Bytes;

const MAX: usize = 1100;
trait Datagram {
    async fn send(&mut self, data: &[u8]) -> Result<()>;
    async fn recv(&mut self) -> Result<Bytes>;
}

#[cfg(test)]
async fn contract(mut a: impl Datagram, mut b: impl Datagram) -> Result<()> {
    tokio::time::timeout(std::time::Duration::from_secs(3), async {
        assert!(a.send(&[0; MAX + 1]).await.is_err());
        for size in [0, 1, 64, 512, MAX] {
            let data = vec![42; size];
            a.send(&data).await?;
            let packet = b.recv().await?;
            assert_eq!(packet, data);
            b.send(&packet).await?;
            assert_eq!(a.recv().await?, data);
        }
        Ok(())
    })
    .await?
}
