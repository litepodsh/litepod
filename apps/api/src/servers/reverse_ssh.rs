//! Only remote TCP forwarding is accepted. The existing OpenSSH client still
//! authenticates the actual server, including its independently pinned host key.
use std::{sync::Arc, time::Duration};

use hmac::{Hmac, KeyInit, Mac};
use russh::{
    keys::{
        Algorithm, EcdsaCurve, PrivateKey,
        ssh_key::{LineEnding, private::Ed25519Keypair},
    },
    server::{self, Auth, Session, VerifiedPublicKey},
};
use sha2::{Digest, Sha256};
use sqlx::SqlitePool;
use tokio::{net::TcpListener, sync::Semaphore, task::JoinSet};

use super::{
    model::{IngressMode, SshTarget},
    repository::ServerRecord,
    ssh::SshExecutor,
};
use crate::{
    dtos::{response::AppError, server::CreateServerRequest},
    state::state::SharedState,
    utils::security::{decrypt_data, encrypt_data, get_encryption_key},
};

struct Receiver {
    host: String,
    port: u16,
    task: tokio::task::JoinHandle<()>,
}
static RECEIVER: tokio::sync::Mutex<Option<Receiver>> = tokio::sync::Mutex::const_new(None);
const LOCAL: &str = "127.0.0.1";
/// 2222 is the usual Git-over-SSH port of Forgejo and Gitea, so new receivers avoid it.
pub const DEFAULT_PORT: u16 = 7022;
/// Each server's forward listens on 127.0.0.1 in this range; the receiver binds 0.0.0.0.
const FORWARD_PORTS: std::ops::RangeInclusive<u16> = 20_001..=30_000;

pub fn enabled() -> bool {
    RECEIVER.try_lock().is_ok_and(|r| r.is_some())
}

/// The port the running receiver listens on, for the server setup instructions.
pub fn port() -> Option<u16> {
    RECEIVER.try_lock().ok()?.as_ref().map(|r| r.port)
}

// A stable, domain-separated host identity across API container replacements.
fn host_key() -> PrivateKey {
    let mut mac = Hmac::<Sha256>::new_from_slice(&get_encryption_key()).expect("HMAC key");
    mac.update(b"litepod/reverse-ssh/host-ed25519/v1");
    Ed25519Keypair::from_seed(&mac.finalize().into_bytes().into()).into()
}

const P256: Algorithm = Algorithm::Ecdsa {
    curve: EcdsaCurve::NistP256,
};

async fn host_keys(db: &SqlitePool) -> Result<Vec<PrivateKey>, AppError> {
    let query = "SELECT ecdsa_encrypted FROM reverse_ssh_host_key WHERE id = 1";
    let secret = get_encryption_key();
    let encrypted: String = match sqlx::query_scalar(query).fetch_optional(db).await? {
        Some(value) => value,
        None => {
            let pem = PrivateKey::random(&mut rand::rng(), P256)
                .and_then(|key| key.to_openssh(LineEnding::LF))
                .map_err(|e| AppError::InternalError(e.to_string()))?;
            sqlx::query(
                "INSERT OR IGNORE INTO reverse_ssh_host_key (id, ecdsa_encrypted) VALUES (1, ?)",
            )
            .bind(encrypt_data(&pem, &secret).map_err(AppError::InternalError)?)
            .execute(db)
            .await?;
            sqlx::query_scalar(query).fetch_one(db).await?
        }
    };
    let pem = decrypt_data(&encrypted, &secret).map_err(AppError::InternalError)?;
    let ecdsa =
        PrivateKey::from_openssh(pem).map_err(|e| AppError::InternalError(e.to_string()))?;
    Ok(vec![host_key(), ecdsa])
}

pub async fn settings(state: &SharedState) -> Result<(String, u16), AppError> {
    if let Some((host, port)) = sqlx::query_as::<_, (String, i64)>(
        "SELECT host, port FROM reverse_ssh_settings WHERE id = 1",
    )
    .fetch_optional(&state.db)
    .await?
    {
        return Ok((host, u16::try_from(port).unwrap_or(DEFAULT_PORT)));
    }
    // An unattended install never saved a row; servers it already enrolled dial 2222.
    let enrolled =
        sqlx::query_scalar::<_, i64>("SELECT EXISTS(SELECT 1 FROM servers WHERE reverse_ssh = 1)")
            .fetch_one(&state.db)
            .await?
            != 0;
    Ok((
        std::env::var("LITEPOD_REVERSE_SSH_HOST").unwrap_or_default(),
        if enrolled { 2222 } else { DEFAULT_PORT },
    ))
}

pub async fn start(state: &SharedState) {
    if state.is_cloud {
        return;
    }
    let result = async {
        let (host, port) = settings(state).await?;
        if !host.is_empty() {
            configure(state, &host, port, false).await?;
        }
        Ok::<_, AppError>(())
    }
    .await;
    if let Err(error) = result {
        tracing::error!(%error, "Reverse SSH unavailable");
    }
}

pub async fn configure(
    state: &SharedState,
    host: &str,
    port: u16,
    save: bool,
) -> Result<(), AppError> {
    if state.is_cloud {
        return Err(AppError::InsufficientPermissions);
    }
    if !host.is_empty()
        && (host.contains(':')
            || host.trim() != host
            || SshTarget::parse(host, 2222, "litepod").is_err())
    {
        return Err(AppError::ValidationError(
            "Enter a hostname or IPv4 address without a scheme or port".into(),
        ));
    }
    if port < 1024 || FORWARD_PORTS.contains(&port) {
        return Err(AppError::ValidationError(format!(
            "Choose a port from 1024 to 65535 outside {}-{}",
            FORWARD_PORTS.start(),
            FORWARD_PORTS.end()
        )));
    }
    let mut current = RECEIVER.lock().await;
    if save
        && settings(state).await? != (host.to_owned(), port)
        && sqlx::query_scalar::<_, i64>(
            "SELECT EXISTS(SELECT 1 FROM servers WHERE reverse_ssh = 1)",
        )
        .fetch_one(&state.db)
        .await?
            != 0
    {
        return Err(AppError::ResourceInUse(
            "Remove registered reverse SSH servers before changing the receiver host or port"
                .into(),
        ));
    }
    let previous = current.as_ref().map(|r| r.port);
    let listener = if !host.is_empty() && previous != Some(port) {
        Some((
            host_keys(&state.db).await?,
            TcpListener::bind(if cfg!(test) {
                (LOCAL, 0)
            } else {
                ("0.0.0.0", port)
            })
            .await
            .map_err(|e| AppError::ResourceInUse(format!("TCP {port} is unavailable: {e}")))?,
        ))
    } else {
        None
    };
    super::ssh_gateway::configure(state, (!host.is_empty()).then_some(port)).await?;
    if save && let Err(error) = sqlx::query("INSERT INTO reverse_ssh_settings (id, host, port) VALUES (1, ?, ?) ON CONFLICT(id) DO UPDATE SET host = excluded.host, port = excluded.port")
        .bind(host).bind(i64::from(port)).execute(&state.db).await {
        let _ = super::ssh_gateway::configure(state, previous).await;
        return Err(error.into());
    }
    if let Some((keys, listener)) = listener {
        if let Some(old) = current.take() {
            old.task.abort();
            let _ = old.task.await;
        }
        *current = Some(Receiver {
            host: host.to_owned(),
            port,
            task: tokio::spawn(serve(listener, state.db.clone(), keys)),
        });
    } else if host.is_empty() {
        if let Some(old) = current.take() {
            old.task.abort();
            let _ = old.task.await;
        }
    } else if let Some(receiver) = current.as_mut() {
        receiver.host = host.to_owned();
    }
    Ok(())
}

async fn serve(listener: TcpListener, db: SqlitePool, keys: Vec<PrivateKey>) {
    let config = Arc::new(server::Config {
        keys,
        inactivity_timeout: Some(Duration::from_secs(60)),
        keepalive_interval: Some(Duration::from_secs(15)),
        max_auth_attempts: 3,
        ..Default::default()
    });
    let handshakes = Arc::new(Semaphore::new(32));
    loop {
        let Ok((stream, _)) = listener.accept().await else {
            tokio::time::sleep(Duration::from_secs(1)).await;
            continue;
        };
        let Ok(permit) = handshakes.clone().try_acquire_owned() else {
            continue;
        };
        // run_stream bypasses russh’s listener: disable Nagle here so small
        // forwarded requests need not wait for an ACK on the outer tunnel.
        let _ = stream.set_nodelay(true);
        let (ready, connected) = tokio::sync::oneshot::channel();
        let handler = Tunnel {
            db: db.clone(),
            authorized: None,
            ready: Some(ready),
            forward: JoinSet::new(),
        };
        let config = config.clone();
        tokio::spawn(async move {
            let timeout = Duration::from_secs(15);
            let Ok(Ok(mut session)) =
                tokio::time::timeout(timeout, server::run_stream(config, stream, handler)).await
            else {
                return;
            };
            tokio::select! {
                _ = &mut session => return,
                result = tokio::time::timeout(timeout, connected) => {
                    if !matches!(result, Ok(Ok(()))) {
                        let _ = session.handle().disconnect(russh::Disconnect::ByApplication, "Forward required".into(), String::new()).await;
                        return;
                    }
                }
            }
            drop(permit);
            let _ = session.await;
        });
    }
}

pub async fn target(
    state: &SharedState,
    request: &CreateServerRequest,
) -> Result<SshTarget, AppError> {
    if state.is_cloud
        || !enabled()
        || !matches!(
            request.ingress_mode,
            IngressMode::PrivateOnly | IngressMode::PrivateRelay
        )
    {
        return Err(AppError::ValidationError(
            "Reverse SSH needs an enabled self-hosted receiver and private ingress".into(),
        ));
    }
    // The partial unique index also protects simultaneous registrations.
    let ports: Vec<i64> = sqlx::query_scalar("SELECT ssh_port FROM servers WHERE reverse_ssh = 1")
        .fetch_all(&state.db)
        .await?;
    let first = rand::random_range(0..10000u16);
    for offset in 0..10000 {
        let port = 20_001 + (first + offset) % 10_000;
        if (state.port_range.0..=state.port_range.1).contains(&i64::from(port)) {
            continue;
        }
        if !ports.contains(&i64::from(port)) && TcpListener::bind((LOCAL, port)).await.is_ok() {
            return SshTarget::parse(LOCAL, port, &request.user);
        }
    }
    Err(AppError::ResourceInUse("No free reverse SSH port".into()))
}

fn hash(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

pub async fn command(
    state: &SharedState,
    server: &ServerRecord,
) -> Result<Option<String>, AppError> {
    let (host, receiver_port) = RECEIVER
        .lock()
        .await
        .as_ref()
        .map(|r| (r.host.clone(), r.port))
        .ok_or_else(|| AppError::ValidationError("Reverse SSH is disabled".into()))?;
    issue_command(state, server, &host, receiver_port).await
}

async fn issue_command(
    state: &SharedState,
    server: &ServerRecord,
    host: &str,
    receiver_port: u16,
) -> Result<Option<String>, AppError> {
    if state.is_cloud || !server.reverse_ssh {
        return Err(AppError::ResourceNotFound);
    }
    let key = SshExecutor::public_keys(server).await?;
    let user = server
        .ssh_user
        .as_deref()
        .ok_or(AppError::ResourceNotFound)?;
    let port = server.ssh_port.ok_or(AppError::ResourceNotFound)?;
    SshTarget::parse(LOCAL, port, user)?;
    let id = uuid::Uuid::parse_str(&server.id).map_err(|_| AppError::ResourceNotFound)?;
    let mut receiver = String::new();
    for key in host_keys(&state.db).await? {
        let public = key
            .public_key()
            .to_openssh()
            .map_err(|e| AppError::InternalError(e.to_string()))?;
        receiver.push_str(&format!("[{host}]:{receiver_port} {public}\n"));
    }
    let token = hex::encode(rand::random::<[u8; 24]>());
    let updated = sqlx::query("UPDATE servers SET tunnel_token_hash = ?, tunnel_expires_at = ? WHERE id = ? AND reverse_ssh = 1 AND tunnel_key IS NULL")
        .bind(hash(&token)).bind(crate::utils::now_secs() + 600).bind(&server.id).execute(&state.db).await?;
    if updated.rows_affected() == 0 {
        return Ok(None);
    }
    Ok(Some(format!(
        include_str!("reverse_ssh.sh"),
        user = user,
        id = id,
        port = port,
        host = host,
        receiver_port = receiver_port,
        receiver = receiver,
        token = token,
        key = key
    )))
}

// The random SSH username enrolls one verified public key. Subsequent connections
// must prove possession of that same key, even if the username becomes known.
async fn authorize(
    db: &SqlitePool,
    token: &str,
    key: &str,
) -> Result<Option<(String, i64)>, sqlx::Error> {
    let digest = hash(token);
    sqlx::query("UPDATE servers SET tunnel_key = ?, tunnel_expires_at = NULL WHERE reverse_ssh = 1 AND tunnel_token_hash = ? AND tunnel_key IS NULL AND tunnel_expires_at > ?")
        .bind(key).bind(&digest).bind(crate::utils::now_secs()).execute(db).await?;
    sqlx::query_as("SELECT id, ssh_port FROM servers WHERE reverse_ssh = 1 AND tunnel_token_hash = ? AND tunnel_key = ?")
        .bind(digest).bind(key).fetch_optional(db).await
}

struct Tunnel {
    db: SqlitePool,
    authorized: Option<(String, i64)>,
    ready: Option<tokio::sync::oneshot::Sender<()>>,
    forward: JoinSet<()>,
}

impl server::Handler for Tunnel {
    type Error = russh::Error;

    async fn auth_publickey(
        &mut self,
        user: &str,
        key: VerifiedPublicKey<'_>,
    ) -> Result<Auth, Self::Error> {
        if user.len() != 48 || !matches!(key.public_key.algorithm(), Algorithm::Ed25519 | P256) {
            return Ok(Auth::reject());
        }
        let fingerprint = key
            .public_key
            .fingerprint(russh::keys::HashAlg::Sha256)
            .to_string();
        self.authorized = authorize(&self.db, user, &fingerprint)
            .await
            .map_err(|_| russh::Error::Disconnect)?;
        Ok(if self.authorized.is_some() {
            Auth::Accept
        } else {
            Auth::reject()
        })
    }

    async fn tcpip_forward(
        &mut self,
        address: &str,
        port: &mut u32,
        session: &mut Session,
    ) -> Result<bool, Self::Error> {
        let Some((id, assigned)) = self.authorized.take() else {
            return Ok(false);
        };
        if address != LOCAL || i64::from(*port) != assigned {
            return Ok(false);
        }
        let Ok(listener) = TcpListener::bind((LOCAL, *port as u16)).await else {
            return Ok(false);
        };
        let db = self.db.clone();
        let handle = session.handle();
        let port = *port;
        self.forward.spawn(async move {
            let mut channels = JoinSet::new();
            let mut check = tokio::time::interval(Duration::from_secs(5));
            loop {
                let socket = tokio::select! {
                    _ = check.tick() => None,
                    result = listener.accept() => match result { Ok(pair) => Some(pair), Err(_) => break },
                    _ = channels.join_next(), if !channels.is_empty() => continue,
                };
                // A deleted server must lose both the listener and its live channels.
                if !matches!(sqlx::query_scalar::<_,i64>("SELECT 1 FROM servers WHERE id = ? AND reverse_ssh = 1 AND ssh_port = ?")
                    .bind(&id).bind(i64::from(port)).fetch_optional(&db).await, Ok(Some(1))) { break; }
                let Some((mut socket, peer)) = socket else { continue };
                let _ = socket.set_nodelay(true);
                let handle = handle.clone();
                channels.spawn(async move {
                    if let Ok(channel) = handle.channel_open_forwarded_tcpip(LOCAL, port, LOCAL, u32::from(peer.port())).await {
                        // Match russh’s 32 KiB packet size without waiting for a full buffer.
                        const PACKET: usize = 32 * 1024;
                        let _ = tokio::io::copy_bidirectional_with_sizes(
                            &mut socket, &mut channel.into_stream(), PACKET, PACKET,
                        ).await;
                    }
                });
            }
            drop(channels);
            let _ = handle.disconnect(russh::Disconnect::ByApplication, "Tunnel closed".into(), String::new()).await;
        });
        if let Some(ready) = self.ready.take() {
            let _ = ready.send(());
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::servers::{model::PodmanMode, repository, ssh::SecretFile};
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpStream,
        process::Command,
        time::{sleep, timeout},
    };

    #[tokio::test]
    async fn panel_configuration_is_persistent_and_sysadmin_only() {
        use crate::handler::settings::{ReverseSshRequest, update_reverse_ssh_handler};
        use axum::{Extension, Json, extract::State};
        let (state, path) = crate::testing::test_state().await;
        let request = || {
            Json(
                serde_json::from_value::<ReverseSshRequest>(
                    serde_json::json!({"host":"panel.example.org"}),
                )
                .unwrap(),
            )
        };
        let result = update_reverse_ssh_handler(
            State(state.clone()),
            Extension(crate::testing::auth_user("viewer")),
            request(),
        )
        .await;
        assert!(matches!(result, Err(AppError::InsufficientPermissions)));
        for invalid in [
            "https://panel.example.org",
            "host:7022",
            "a\nUser root",
            "-oTest",
        ] {
            assert!(
                configure(&state, invalid, DEFAULT_PORT, true)
                    .await
                    .is_err()
            );
        }
        for port in [22, 20_001, 30_000] {
            assert!(
                configure(&state, "panel.example.org", port, true)
                    .await
                    .is_err()
            );
        }
        let _ = update_reverse_ssh_handler(
            State(state.clone()),
            Extension(crate::testing::sysadmin_user("editor")),
            request(),
        )
        .await
        .unwrap();
        assert!(enabled());
        assert_eq!(
            settings(&state).await.unwrap(),
            ("panel.example.org".to_owned(), DEFAULT_PORT)
        );
        configure(&state, "panel.example.org", 2223, true)
            .await
            .unwrap();
        assert_eq!(RECEIVER.lock().await.as_ref().map(|r| r.port), Some(2223));
        assert_eq!(settings(&state).await.unwrap().1, 2223);
        configure(&state, "", 2223, true).await.unwrap();
        assert!(!enabled());
        assert_eq!(settings(&state).await.unwrap().0, "");
        drop(state);
        crate::testing::cleanup_database(&path);
    }

    #[tokio::test]
    async fn openssh_enrollment_forwarding_and_revocation() {
        check_tunnel(crate::servers::model::SshKeyType::Ed25519).await;
        check_tunnel(crate::servers::model::SshKeyType::Ecdsa).await;
    }

    async fn check_tunnel(kind: crate::servers::model::SshKeyType) {
        let (state, path) = crate::testing::test_state().await;
        let listener = TcpListener::bind((LOCAL, 0)).await.unwrap();
        let receiver = listener.local_addr().unwrap().port();
        let task = tokio::spawn(serve(
            listener,
            state.db.clone(),
            host_keys(&state.db).await.unwrap(),
        ));
        let destination = TcpListener::bind((LOCAL, 0)).await.unwrap();
        let dest_port = destination.local_addr().unwrap().port();
        let port = TcpListener::bind((LOCAL, 0))
            .await
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let id = uuid::Uuid::now_v7().to_string();
        let target = SshTarget::parse(LOCAL, port, "litepod").unwrap();
        let key = SshExecutor::generate_keys(&target, Some(kind))
            .await
            .unwrap()
            .remove(0);
        let record = repository::insert_pending(
            &state,
            &id,
            "organization-a",
            "home",
            &target,
            &[],
            &key.private_key_encrypted,
            IngressMode::PrivateRelay,
            PodmanMode::Rootless,
            None,
            "deploy",
            true,
        )
        .await
        .unwrap();
        assert!(record.reverse_ssh);
        let token = "a".repeat(48);
        sqlx::query("UPDATE servers SET tunnel_token_hash = ?, tunnel_expires_at = 1 WHERE id = ?")
            .bind(hash(&token))
            .bind(&id)
            .execute(&state.db)
            .await
            .unwrap();
        assert!(
            authorize(&state.db, &token, "expired")
                .await
                .unwrap()
                .is_none()
        );
        let script = issue_command(&state, &record, LOCAL, receiver)
            .await
            .unwrap()
            .unwrap();
        let token = script
            .lines()
            .find_map(|l| l.strip_prefix("    User "))
            .unwrap();
        let config = script
            .split_once("<<'CONFIG'\n")
            .unwrap()
            .1
            .split_once("\nCONFIG")
            .unwrap()
            .0;
        let config = config.replace(" 127.0.0.1:22", &format!(" 127.0.0.1:{dest_port}"));
        let body = script
            .split_once('\n')
            .unwrap()
            .1
            .trim_end_matches("LITEPOD_TUNNEL\n");
        assert!(
            Command::new("bash")
                .args(["-n", "-c", body])
                .status()
                .await
                .unwrap()
                .success()
        );
        let pins = script
            .split_once("printf '%s' '")
            .unwrap()
            .1
            .split_once("' > \"$dir/known_hosts\"")
            .unwrap()
            .0;
        assert!(pins.contains(" ssh-ed25519 ") && pins.contains(" ecdsa-sha2-nistp256 "));
        let known = SecretFile::write(pins).unwrap();
        let config = format!("{config}\n    HostKeyAlgorithms {}\n", kind.algorithm());
        let identity = SshExecutor::decrypt_key(&key.private_key_encrypted).unwrap();
        let config = config
            .replace(
                &format!("~/.ssh/litepod-{id}/known_hosts"),
                known.path().to_str().unwrap(),
            )
            .replace(
                &format!("~/.ssh/litepod-{id}/key"),
                identity.path().to_str().unwrap(),
            );
        let connect = |config: &SecretFile| {
            Command::new("ssh")
                .kill_on_drop(true)
                .args(["-qNT", "-F"])
                .arg(config.path())
                .arg("litepod")
                .spawn()
                .unwrap()
        };
        let invalid =
            SecretFile::write(&config.replace("RemoteForward 127.0.0.1", "RemoteForward 0.0.0.0"))
                .unwrap();
        let valid = SecretFile::write(&config).unwrap();
        let denied = timeout(Duration::from_secs(10), connect(&invalid).wait())
            .await
            .unwrap()
            .unwrap();
        assert!(!denied.success());
        assert!(
            authorize(&state.db, token, "different key")
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            issue_command(&state, &record, LOCAL, 2222)
                .await
                .unwrap()
                .is_none()
        );
        let mut client = connect(&valid);
        timeout(Duration::from_secs(10), async {
            let mut stream = loop {
                if let Ok(socket) = TcpStream::connect((LOCAL, port)).await {
                    break socket;
                }
                assert!(client.try_wait().unwrap().is_none());
                sleep(Duration::from_millis(25)).await;
            };
            let (mut remote, _) = destination.accept().await.unwrap();
            stream.write_all(b"hello").await.unwrap();
            let mut bytes = [0; 5];
            remote.read_exact(&mut bytes).await.unwrap();
            assert_eq!(&bytes, b"hello");
            remote.write_all(b"world").await.unwrap();
            stream.read_exact(&mut bytes).await.unwrap();
            assert_eq!(&bytes, b"world");
            // Mix small messages with transfers spanning multiple SSH packets.
            for size in [1, 131_073, 17] {
                let payload = vec![42; size];
                let mut received = vec![0; size];
                tokio::try_join!(stream.write_all(&payload), remote.read_exact(&mut received))
                    .unwrap();
                assert_eq!(received, payload);
                received.fill(0);
                tokio::try_join!(remote.write_all(&payload), stream.read_exact(&mut received))
                    .unwrap();
                assert_eq!(received, payload);
            }
            // A second SSH server behind the tunnel exercises Litepod's normal key scan.
            let inner = tokio::spawn(serve(
                destination,
                state.db.clone(),
                host_keys(&state.db).await.unwrap(),
            ));
            let observed = SshExecutor::discover_host_key(&target).await.unwrap();
            assert_eq!(
                observed.value,
                host_key()
                    .public_key()
                    .fingerprint(russh::keys::HashAlg::Sha256)
                    .to_string()
            );
            inner.abort();
            repository::delete(&state, &id).await.unwrap();
            let _ = TcpStream::connect((LOCAL, port)).await;
            client.wait().await.unwrap();
            assert!(TcpStream::connect((LOCAL, port)).await.is_err());
        })
        .await
        .unwrap();
        task.abort();
        drop(state);
        crate::testing::cleanup_database(&path);
    }
}
