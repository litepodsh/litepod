use super::*;
use std::time::{Duration, Instant};
// Drop at the responder, not on the encrypted network path.
async fn sample(name: &str, mut a: impl Datagram, mut b: impl Datagram) -> Result<()> {
    for size in [64, 512, MAX] {
        let mut times = Vec::new();
        let mut data = vec![0; size];
        for seq in 1u32..=1000 {
            data[..4].copy_from_slice(&seq.to_be_bytes());
            let start = Instant::now();
            a.send(&data).await?;
            let packet = b.recv().await?;
            assert_eq!(packet, data);
            if seq % 100 == 0 {
                continue;
            }
            b.send(&packet).await?;
            assert_eq!(a.recv().await?, data);
            times.push(start.elapsed());
        }
        times.sort_unstable();
        assert_eq!(times.len(), 990);
        println!(
            "{name} {size} B: 990/1000 (10 descartes programados), RTT p50 {:?}, p99 {:?}",
            times[494], times[980]
        );
    }
    Ok(())
}
#[tokio::test]
async fn compare() -> Result<()> {
    tokio::time::timeout(Duration::from_secs(15), async {
        let (a, b) = wg::pair().await?;
        sample("WG", a, b).await?;
        let (a, b) = quic::pair().await?;
        sample("QUIC", a, b).await
    })
    .await?
}
