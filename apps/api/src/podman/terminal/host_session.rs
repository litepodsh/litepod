//! Server shells that outlive their WebSocket.
//!
//! A dropped socket (a Caddy reload, a network blip, a laptop waking up) used to
//! hang up the PTY with it, killing whatever ran in the shell. A session now
//! detaches instead: the PTY keeps running for `RESUME_GRACE` while its output
//! goes to a scrollback buffer, and the same user can reattach with the session
//! id and the byte offset it last saw. Only an explicit `{"type":"close"}` from
//! the client, the shell exiting, or the grace period running out end it.
use std::{
    collections::{HashMap, VecDeque},
    io::{Read, Write},
    sync::{Arc, LazyLock, Mutex},
    time::Duration,
};

use axum::extract::ws::{Message, WebSocket};
use futures_util::{SinkExt, StreamExt};
use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};
use serde::Deserialize;
use tokio::sync::mpsc;

use crate::{servers::ssh::SecretFile, servers::terminal, state::state::SharedState};

/// How long a detached shell waits for its client. The UI retries 10 times,
/// 10 seconds apart, so this leaves room for the last attempt.
pub const RESUME_GRACE: Duration = Duration::from_secs(150);
/// Output kept for a reattaching client: enough to cover a long install log.
const SCROLLBACK: usize = 1 << 20;

/// Who may reattach: the same user, on the same server of the same organization.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Owner {
    pub organization_id: String,
    pub server_id: String,
    pub user_id: String,
}

enum Event {
    Attached,
    Detached,
    Close,
    Exited,
}

struct Output {
    buffer: VecDeque<u8>,
    /// Absolute offset of `buffer[0]` in everything the shell has printed.
    start: u64,
    attached: Option<(u64, mpsc::Sender<Vec<u8>>)>,
    generation: u64,
    ended: bool,
}

pub struct HostSession {
    id: String,
    owner: Owner,
    output: Mutex<Output>,
    writer: Mutex<Box<dyn Write + Send>>,
    master: Mutex<Option<Box<dyn MasterPty + Send>>>,
    events: mpsc::UnboundedSender<Event>,
    // SSH reads the identity and known-hosts files for as long as it runs.
    _secret_files: Vec<SecretFile>,
}

static SESSIONS: LazyLock<Mutex<HashMap<String, Arc<HostSession>>>> =
    LazyLock::new(Default::default);

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum Control {
    Resize { cols: u16, rows: u16 },
    Close,
}

/// The live session `id` when `owner` may reattach to it.
pub fn find(id: &str, owner: &Owner) -> Option<Arc<HostSession>> {
    let session = SESSIONS.lock().unwrap().get(id).cloned()?;
    (session.owner == *owner).then_some(session)
}

/// Starts the PTY and its supervisor. The session row `id` must already exist.
pub async fn spawn(
    state: SharedState,
    id: String,
    owner: Owner,
    argv: Vec<std::ffi::OsString>,
    env: Vec<(String, String)>,
    secret_files: Vec<SecretFile>,
) -> Result<Arc<HostSession>, String> {
    let (master, child, reader, writer) = tokio::task::spawn_blocking(move || {
        let pair = native_pty_system()
            .openpty(PtySize {
                rows: 40,
                cols: 120,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|e| format!("openpty failed: {e}"))?;
        let mut cmd = CommandBuilder::new(&argv[0]);
        for arg in &argv[1..] {
            cmd.arg(arg);
        }
        for (key, value) in &env {
            cmd.env(key, value);
        }
        let child = pair
            .slave
            .spawn_command(cmd)
            .map_err(|e| format!("spawn {:?} failed: {e}", argv[0]))?;
        let reader = pair
            .master
            .try_clone_reader()
            .map_err(|e| format!("clone reader failed: {e}"))?;
        let writer = pair
            .master
            .take_writer()
            .map_err(|e| format!("take writer failed: {e}"))?;
        Ok::<_, String>((pair.master, child, reader, writer))
    })
    .await
    .map_err(|join| format!("PTY setup task panicked: {join}"))??;

    let (events, events_rx) = mpsc::unbounded_channel();
    let session = Arc::new(HostSession {
        id: id.clone(),
        owner,
        output: Mutex::new(Output {
            buffer: VecDeque::new(),
            start: 0,
            attached: None,
            generation: 0,
            ended: false,
        }),
        writer: Mutex::new(writer),
        master: Mutex::new(Some(master)),
        events,
        _secret_files: secret_files,
    });
    SESSIONS.lock().unwrap().insert(id.clone(), session.clone());
    spawn_reader(session.clone(), reader);
    tokio::spawn(supervise(state, session.clone(), child, events_rx));
    Ok(session)
}

fn spawn_reader(session: Arc<HostSession>, mut reader: Box<dyn Read + Send>) {
    std::thread::spawn(move || {
        let mut buf = [0u8; 8192];
        loop {
            let n = match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => n,
                Err(error) => {
                    tracing::debug!(session = %session.id, %error, "terminal: PTY read ended");
                    break;
                }
            };
            let chunk = buf[..n].to_vec();
            let sender = {
                let mut output = session.output.lock().unwrap();
                output.buffer.extend(&chunk);
                let excess = output.buffer.len().saturating_sub(SCROLLBACK);
                if excess > 0 {
                    output.buffer.drain(..excess);
                    output.start += excess as u64;
                }
                output.attached.as_ref().map(|(_, sender)| sender.clone())
            };
            // A detached or replaced client just misses the live copy; the
            // chunk is already in the scrollback a reattach replays.
            if let Some(sender) = sender {
                let _ = sender.blocking_send(chunk);
            }
        }
        // Dropping the sender lets an attached client drain and then close.
        session.output.lock().unwrap().attached = None;
        let _ = session.events.send(Event::Exited);
    });
}

/// A client's hold on a session: its generation, where the replay starts, the
/// missed output to send first, and the live output after it.
struct Attachment {
    generation: u64,
    from: u64,
    replay: Vec<u8>,
    feed: mpsc::Receiver<Vec<u8>>,
}

impl HostSession {
    /// Takes over the session for a new client: replaces any attached one and
    /// returns the output from `offset` (or the whole scrollback when that is
    /// gone), the offset that replay starts at, and the live feed after it.
    fn attach(&self, offset: Option<u64>) -> Option<Attachment> {
        let mut output = self.output.lock().unwrap();
        if output.ended {
            return None;
        }
        let end = output.start + output.buffer.len() as u64;
        let from = offset
            .filter(|offset| (output.start..=end).contains(offset))
            .unwrap_or(output.start);
        let replay = output
            .buffer
            .iter()
            .skip((from - output.start) as usize)
            .copied()
            .collect();
        let (sender, receiver) = mpsc::channel(64);
        output.generation += 1;
        let generation = output.generation;
        output.attached = Some((generation, sender));
        drop(output);
        let _ = self.events.send(Event::Attached);
        Some(Attachment {
            generation,
            from,
            replay,
            feed: receiver,
        })
    }

    /// Lets go of the client `generation` unless another one took over.
    fn detach(&self, generation: u64) {
        let mut output = self.output.lock().unwrap();
        if output.ended || output.attached.as_ref().map(|(g, _)| *g) != Some(generation) {
            return;
        }
        output.attached = None;
        drop(output);
        let _ = self.events.send(Event::Detached);
    }

    fn write(&self, bytes: &[u8]) {
        let mut writer = self.writer.lock().unwrap();
        let _ = writer.write_all(bytes);
        let _ = writer.flush();
    }

    fn resize(&self, cols: u16, rows: u16) {
        if let Some(master) = self.master.lock().unwrap().as_ref() {
            let _ = master.resize(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            });
        }
    }
}

/// Bridges one WebSocket to the session until the socket goes away, the client
/// asks to close the shell, the shell exits, or another client takes over.
pub async fn serve(ws: WebSocket, session: Arc<HostSession>, offset: Option<u64>) {
    let (mut tx, mut rx) = ws.split();
    let Some(Attachment {
        generation,
        from,
        replay,
        mut feed,
    }) = session.attach(offset)
    else {
        let _ = tx.send(session_ended()).await;
        let _ = tx.close().await;
        return;
    };
    let hello = serde_json::json!({ "type": "session", "id": session.id, "offset": from });
    if tx
        .send(Message::Text(hello.to_string().into()))
        .await
        .is_err()
    {
        session.detach(generation);
        return;
    }
    let mut forward = tokio::spawn(async move {
        if !replay.is_empty() && tx.send(Message::Binary(replay.into())).await.is_err() {
            return;
        }
        while let Some(bytes) = feed.recv().await {
            if tx.send(Message::Binary(bytes.into())).await.is_err() {
                return;
            }
        }
        // The shell exited or another client took over: say goodbye properly.
        let _ = tx.close().await;
    });
    let mut close = false;
    loop {
        tokio::select! {
            _ = &mut forward => break,
            message = rx.next() => match message {
                Some(Ok(Message::Binary(bytes))) => session.write(&bytes),
                Some(Ok(Message::Text(text))) => match serde_json::from_str(&text) {
                    Ok(Control::Resize { cols, rows }) => session.resize(cols, rows),
                    Ok(Control::Close) => {
                        close = true;
                        break;
                    }
                    Err(_) => {}
                },
                // A close frame is not intent: Caddy sends one to both sides
                // when it reloads its config. Only `{"type":"close"}` is.
                Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                Some(Ok(_)) => {}
            }
        }
    }
    forward.abort();
    if close {
        let _ = session.events.send(Event::Close);
    } else {
        session.detach(generation);
    }
}

/// The frame a client gets when the shell it wants to resume is gone, so it
/// stops retrying instead of opening the same dead end ten times.
pub fn session_ended() -> Message {
    let frame = serde_json::json!({
        "type": "error",
        "code": "session_ended",
        "message": "This shell has ended",
    });
    Message::Text(frame.to_string().into())
}

async fn supervise(
    state: SharedState,
    session: Arc<HostSession>,
    mut child: Box<dyn Child + Send + Sync>,
    mut events: mpsc::UnboundedReceiver<Event>,
) {
    let mut deadline = None;
    let result = loop {
        let event = match deadline {
            Some(at) => tokio::select! {
                event = events.recv() => event,
                _ = tokio::time::sleep_until(at) => break "disconnected",
            },
            None => events.recv().await,
        };
        match event {
            Some(Event::Attached) => deadline = None,
            Some(Event::Detached) => {
                tracing::info!(session = %session.id, "terminal: client gone, keeping the shell for a reconnect");
                deadline = Some(tokio::time::Instant::now() + RESUME_GRACE);
            }
            Some(Event::Close) => break "closed",
            Some(Event::Exited) => break "closed",
            None => break "disconnected",
        }
    };
    {
        let mut output = session.output.lock().unwrap();
        output.ended = true;
        output.attached = None;
    }
    SESSIONS.lock().unwrap().remove(&session.id);

    // Close the PTY master so ssh gets SIGHUP and winds down, then read its
    // status without blocking. If the child had *already* exited on its own,
    // that exit code is the real reason the session ended — a non-zero code
    // here is usually the remote login shell rejecting the requested shell
    // (e.g. `nu` not on the remote PATH).
    drop(session.master.lock().unwrap().take());
    let exit = tokio::task::spawn_blocking(move || {
        for _ in 0..20 {
            match child.try_wait() {
                Ok(Some(status)) => return Some(status),
                Ok(None) => std::thread::sleep(Duration::from_millis(50)),
                Err(_) => return None,
            }
        }
        let _ = child.kill();
        child.try_wait().ok().flatten()
    })
    .await
    .ok()
    .flatten();
    let note = match &exit {
        Some(status) if status.success() => {
            tracing::info!(session = %session.id, result, "terminal: ssh child exited cleanly");
            None
        }
        Some(status) => {
            tracing::warn!(session = %session.id, result, code = status.exit_code(), "terminal: ssh child exited non-zero");
            Some(format!("ssh exited with code {}", status.exit_code()))
        }
        None => {
            tracing::debug!(session = %session.id, result, "terminal: ssh child status unavailable at teardown");
            None
        }
    };
    terminal::finish_session(&state, &session.id, result, note.as_deref()).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn shell(owner: Owner) -> (Arc<HostSession>, std::path::PathBuf) {
        let (state, path) = crate::testing::test_state().await;
        let session = spawn(
            state,
            uuid::Uuid::now_v7().to_string(),
            owner,
            vec![
                "/bin/sh".into(),
                "-c".into(),
                "printf ready; sleep 30".into(),
            ],
            vec![],
            vec![],
        )
        .await
        .unwrap();
        (session, path)
    }

    fn owner(user: &str) -> Owner {
        Owner {
            organization_id: "org".into(),
            server_id: "server".into(),
            user_id: user.into(),
        }
    }

    #[tokio::test]
    async fn a_detached_shell_keeps_running_and_replays_what_was_missed() {
        let (session, path) = shell(owner("alice")).await;
        let Attachment {
            generation,
            from,
            mut feed,
            ..
        } = session.attach(None).unwrap();
        assert_eq!(from, 0);
        // Wait for the shell's first output, then drop the client.
        let mut seen = Vec::new();
        while !seen.ends_with(b"ready") {
            seen.extend(feed.recv().await.unwrap());
        }
        session.detach(generation);
        assert!(find(&session.id, &owner("alice")).is_some());
        assert!(find(&session.id, &owner("mallory")).is_none());
        // Reattaching from the start replays the scrollback; from the end, nothing.
        let full = session.attach(Some(0)).unwrap();
        assert_eq!(
            (full.from, full.replay.as_slice()),
            (0, b"ready".as_slice())
        );
        let caught_up = session.attach(Some(5)).unwrap();
        assert_eq!((caught_up.from, caught_up.replay.len()), (5, 0));
        let _ = session.events.send(Event::Close);
        crate::testing::cleanup_database(&path);
    }

    #[tokio::test]
    async fn a_new_client_takes_over_and_the_old_one_does_not_detach_it() {
        let (session, path) = shell(owner("alice")).await;
        let first = session.attach(None).unwrap();
        let second = session.attach(None).unwrap();
        session.detach(first.generation);
        let attached = session
            .output
            .lock()
            .unwrap()
            .attached
            .as_ref()
            .map(|(g, _)| *g);
        assert_eq!(attached, Some(second.generation));
        let _ = session.events.send(Event::Close);
        crate::testing::cleanup_database(&path);
    }
}
