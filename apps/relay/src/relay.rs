use super::{sessions::Sessions, *};
use anyhow::ensure;
use std::time::{Duration, Instant};
use tokio::net::UdpSocket;
async fn socket() -> Result<UdpSocket> {
    Ok(UdpSocket::bind("127.0.0.1:0").await?)
}
fn unpack(frame: &[u8]) -> Result<(u64, &[u8])> {
    ensure!((8..=MAX).contains(&frame.len()));
    Ok((u64::from_be_bytes(frame[..8].try_into()?), &frame[8..]))
}
async fn exercise(mut panel: impl Datagram, mut agent: impl Datagram) -> Result<()> {
    let listener = socket().await?;
    let service = socket().await?;
    let clients = [socket().await?, socket().await?];
    let mut sessions = Sessions::default();
    let mut upstream = Vec::new();
    let mut replies = Vec::new();
    for (i, client) in clients.iter().enumerate() {
        client.connect(listener.local_addr()?).await?;
        client.send(&[i as u8]).await?;
    }
    for _ in &clients {
        let mut frame = [0; MAX + 1];
        let (n, addr) = listener.recv_from(&mut frame[8..]).await?;
        ensure!(n <= MAX - 8);
        let id = sessions.open(addr, Instant::now()).unwrap();
        frame[..8].copy_from_slice(&id.to_be_bytes());
        panel.send(&frame[..8 + n]).await?;
        let packet = agent.recv().await?;
        let (id, data) = unpack(&packet)?;
        let remote = socket().await?;
        remote.connect(service.local_addr()?).await?;
        remote.send(data).await?;
        let mut buf = [0; MAX];
        let (n, source) = service.recv_from(&mut buf).await?;
        replies.push((source, buf[..n].to_vec()));
        upstream.push((id, remote));
    }
    for (addr, data) in replies.into_iter().rev() {
        service.send_to(&data, addr).await?;
    }
    for (id, remote) in upstream.into_iter().rev() {
        let mut frame = [0; MAX + 1];
        let n = remote.recv(&mut frame[8..]).await?;
        ensure!(n <= MAX - 8);
        frame[..8].copy_from_slice(&id.to_be_bytes());
        agent.send(&frame[..8 + n]).await?;
        let packet = panel.recv().await?;
        let (id, data) = unpack(&packet)?;
        listener
            .send_to(data, sessions.route(id, Instant::now()).unwrap())
            .await?;
    }
    for (i, client) in clients.iter().enumerate() {
        let mut buf = [0; MAX];
        let n = client.recv(&mut buf).await?;
        assert_eq!(&buf[..n], &[i as u8]);
    }
    Ok(())
}
#[tokio::test]
async fn reversed_replies() -> Result<()> {
    tokio::time::timeout(Duration::from_secs(5), async {
        let (a, b) = wg::pair().await?;
        exercise(a, b).await?;
        let (a, b) = quic::pair().await?;
        exercise(a, b).await
    })
    .await?
}
