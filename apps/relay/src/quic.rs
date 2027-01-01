use super::*;
use quinn::{
    ClientConfig, Connection, Endpoint, ServerConfig,
    rustls::{RootCertStore, pki_types::PrivatePkcs8KeyDer},
};
use std::sync::Arc;
pub struct Peer(#[allow(dead_code)] Endpoint, Connection);
impl Datagram for Peer {
    async fn send(&mut self, data: &[u8]) -> Result<()> {
        anyhow::ensure!(data.len() <= MAX);
        self.1.send_datagram(Bytes::copy_from_slice(data))?;
        Ok(())
    }
    async fn recv(&mut self) -> Result<Bytes> {
        let packet = self.1.read_datagram().await?;
        anyhow::ensure!(packet.len() <= MAX);
        Ok(packet)
    }
}
pub async fn pair() -> Result<(Peer, Peer)> {
    let cert = rcgen::generate_simple_self_signed(vec!["localhost".into()])?;
    let key = PrivatePkcs8KeyDer::from(cert.key_pair.serialize_der());
    let der = cert.cert.der().clone();
    let mut roots = RootCertStore::empty();
    roots.add(der.clone())?;
    let addr = "127.0.0.1:0".parse()?;
    let s = Endpoint::server(ServerConfig::with_single_cert(vec![der], key.into())?, addr)?;
    let mut c = Endpoint::client(addr)?;
    c.set_default_client_config(ClientConfig::with_root_certificates(Arc::new(roots))?);
    let (a, b) = tokio::try_join!(c.connect(s.local_addr()?, "localhost")?, async {
        s.accept().await.unwrap().await
    })?;
    Ok((Peer(c, a), Peer(s, b)))
}
#[tokio::test]
async fn roundtrip() -> Result<()> {
    let (a, b) = pair().await?;
    contract(a, b).await
}
