use super::{
    Datagram, MAX,
    sessions::{LIMIT, Sessions, TTL},
    wg::Peer,
};
use anyhow::{Result, ensure};
use boringtun::x25519::{PublicKey, StaticSecret};
use std::{
    collections::HashMap,
    io::{Read, Write},
    net::SocketAddr,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{net::UdpSocket, sync::mpsc, time::interval};

// Binary stdin/stdout is an authenticated setup channel, never the data plane.
fn exchange(socket: UdpSocket, endpoint: Option<SocketAddr>) -> Result<Peer> {
    let key = StaticSecret::random_from_rng(rand_core::OsRng);
    let public = PublicKey::from(&key);
    std::io::stdout().write_all(public.as_bytes())?;
    std::io::stdout().flush()?;
    let mut other = [0; 32];
    std::io::stdin().read_exact(&mut other)?;
    let remote = PublicKey::from(other);
    ensure!(public != remote && key.diffie_hellman(&remote).was_contributory());
    Ok(Peer::new(socket, key, remote, endpoint))
}
// High byte selects the service in the SSH-negotiated argument order.
const SESSION_MASK: u64 = (1 << 56) - 1;
const PING: &[u8] = b"ping";
const PONG: &[u8] = b"pong";
const LIVE: Duration = Duration::from_secs(15);
fn split(frame: &[u8]) -> Option<(u64, &[u8])> {
    let (id, data) = frame.split_at_checked(8)?;
    Some((u64::from_be_bytes(id.try_into().ok()?), data))
}
pub async fn panel(bind: SocketAddr, services: Vec<SocketAddr>) -> Result<()> {
    ensure!(bind.port() >= 1024 && (1..=64).contains(&services.len()));
    let socket = UdpSocket::bind(bind).await?;
    let mut listeners = Vec::new();
    let mut readers = tokio::task::JoinSet::new();
    let (tx, mut rx) = mpsc::channel(256);
    for (index, service) in services.into_iter().enumerate() {
        ensure!(service.port() >= 1024 && bind.port() != service.port());
        let listener = Arc::new(UdpSocket::bind(service).await?);
        listeners.push((listener.clone(), Sessions::default()));
        let tx = tx.clone();
        readers.spawn(async move {
            let mut frame = [0u8; MAX + 1];
            loop {
                let (n, addr) = listener.recv_from(&mut frame[8..]).await?;
                if tx.send((index, addr, frame, n)).await.is_err() {
                    return Ok::<_, std::io::Error>(());
                }
            }
        });
    }
    let mut peer = exchange(socket, None)?;
    let mut timer = interval(Duration::from_millis(250));
    let mut seen = None::<Instant>;
    let started = Instant::now();
    let mut metrics = interval(Duration::from_secs(5));
    let (mut forwarded, mut replies, mut dropped) = (0u64, 0u64, 0u64);
    loop {
        tokio::select! {
        _=timer.tick()=>peer.tick().await?,
        _=metrics.tick()=>{
            ensure!(seen.unwrap_or(started).elapsed()<LIVE, "sin heartbeat del agente");
            eprintln!("udp services={} active={} forwarded={forwarded} replies={replies} dropped={dropped}",listeners.len(),seen.is_some());
        },
        packet=peer.recv()=>{
        let packet=packet?;
        if packet==PING {seen=Some(Instant::now());peer.send(PONG).await?;}
        else if let Some((id,data))=split(&packet)
            && let Some((socket,sessions))=listeners.get((id>>56) as usize)
            && let Some(addr)=sessions.route(id & SESSION_MASK,Instant::now()){
            if socket.send_to(data,addr).await.is_ok(){replies+=1;}else{dropped+=1;}
        }
        },
        _=readers.join_next()=>anyhow::bail!("UDP listener stopped"),
        Some((index,addr,mut frame,n))=rx.recv()=>{
        if n+8<=MAX && seen.is_some_and(|t|t.elapsed()<LIVE) && let Some(session)=listeners[index].1.open(addr,Instant::now()){
            ensure!(session<=SESSION_MASK);
            let id=((index as u64)<<56)|session;
            frame[..8].copy_from_slice(&id.to_be_bytes());peer.send(&frame[..n+8]).await?;forwarded+=1;
        }else{dropped+=1;}
        }
        }
    }
}
struct Route {
    socket: Arc<UdpSocket>,
    seen: Instant,
    reader: tokio::task::JoinHandle<()>,
}
impl Drop for Route {
    fn drop(&mut self) {
        self.reader.abort();
    }
}
impl Route {
    async fn connect(id: u64, port: u16, tx: mpsc::Sender<Vec<u8>>) -> Result<Self> {
        let socket = Arc::new(UdpSocket::bind("127.0.0.1:0").await?);
        socket
            .connect((std::net::Ipv4Addr::LOCALHOST, port))
            .await?;
        let rx = socket.clone();
        let reader = tokio::spawn(async move {
            let mut frame = [0; MAX + 1];
            frame[..8].copy_from_slice(&id.to_be_bytes());
            while let Ok(n) = rx.recv(&mut frame[8..]).await {
                if n + 8 <= MAX
                    && let Ok(slot) = tx.try_reserve()
                {
                    slot.send(frame[..8 + n].to_vec());
                }
            }
        });
        Ok(Self {
            socket,
            seen: Instant::now(),
            reader,
        })
    }
}
pub async fn agent(endpoint: SocketAddr, ports: Vec<u16>) -> Result<()> {
    ensure!(
        endpoint.is_ipv4()
            && endpoint.port() >= 1024
            && (1..=64).contains(&ports.len())
            && ports.iter().all(|p| *p >= 1024)
    );
    let mut peer = exchange(UdpSocket::bind("0.0.0.0:0").await?, Some(endpoint))?;
    let mut routes = HashMap::<u64, Route>::new();
    let (tx, mut rx) = mpsc::channel::<Vec<u8>>(256);
    let mut timer = interval(Duration::from_millis(250));
    let mut heartbeat = interval(Duration::from_secs(5));
    let mut last = Instant::now();
    let mut ready = false;
    loop {
        tokio::select! {
        _=timer.tick()=>peer.tick().await?,
        _=heartbeat.tick()=>{
        routes.retain(|_,r|r.seen.elapsed()<TTL && !r.reader.is_finished());
        if last.elapsed()>LIVE {anyhow::bail!("relay heartbeat timeout");}
        peer.send(PING).await?;
        },
        Some(frame)=rx.recv()=>peer.send(&frame).await?,
        packet=peer.recv()=>{
        let packet=packet?;
        if packet==PONG {last=Instant::now();if !ready{eprintln!("relay ready");ready=true;}continue;}
        let Some((id,data))=split(&packet) else{continue};
        let Some(&port)=ports.get((id>>56) as usize) else{continue};
        if !routes.contains_key(&id) && routes.len()<LIMIT && let Ok(route)=Route::connect(id,port,tx.clone()).await{routes.insert(id,route);}
        if let Some(route)=routes.get_mut(&id){route.seen=Instant::now();let _=route.socket.send(data).await;}
        }
        }
    }
}
