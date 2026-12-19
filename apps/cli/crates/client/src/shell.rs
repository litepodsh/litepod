use super::{App, Client, t};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use tokio::{
    net::TcpStream,
    time::{Duration, timeout},
};
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream, connect_async,
    tungstenite::{
        Message,
        client::IntoClientRequest,
        http::{HeaderValue, header},
    },
};

#[derive(Deserialize)]
pub struct Container {
    pub container_name: String,
    pub service: Option<String>,
    pub status: String,
}

pub const SHELLS: [&str; 6] = ["sh", "bash", "zsh", "fish", "nu", "pwsh"];

pub struct Shell(WebSocketStream<MaybeTlsStream<TcpStream>>);

impl Client {
    pub async fn containers(&self, org: &str, app: &App) -> Result<Vec<Container>, &'static str> {
        let mut path = app.path(org);
        path.push("log-targets");
        let mut targets: Vec<Container> = self.get(&path).await?;
        targets.retain(|c| {
            let status = c.status.to_ascii_lowercase();
            status.starts_with("running") || status.starts_with("up")
        });
        Ok(targets)
    }

    pub async fn shell(
        &self,
        org: &str,
        app: &App,
        container: &str,
        shell: &str,
    ) -> Result<Shell, &'static str> {
        #[derive(Serialize)]
        struct Exec {
            command: Vec<String>,
            tty: bool,
        }
        #[derive(Deserialize)]
        struct Created {
            exec_id: String,
        }

        if !SHELLS.contains(&shell) {
            return Err(t("shell_failed"));
        }
        let mut path = app.path(org);
        path.extend(["containers", container, "exec"]);
        let command = match shell {
            "pwsh" => vec![
                "/usr/bin/env".into(),
                "pwsh".into(),
                "-Login".into(),
                "-NoLogo".into(),
            ],
            "nu" => vec!["/bin/nu".into(), "-i".into()],
            _ => vec![format!("/bin/{shell}"), "-i".into()],
        };
        let response = self
            .http
            .post(self.endpoint(&path)?)
            .header(header::ORIGIN, self.host())
            .bearer_auth(&self.token)
            .json(&Exec { command, tty: true })
            .send()
            .await
            .map_err(|_| t("connect_error"))?;
        match response.status().as_u16() {
            200 => {}
            401 => return Err(t("expired")),
            403 => return Err(t("shell_denied")),
            _ => return Err(t("shell_failed")),
        }
        let created: Created = response.json().await.map_err(|_| t("incompatible"))?;
        path.extend([&created.exec_id, "ws"]);
        let mut url = self.endpoint(&path)?;
        url.set_scheme(if self.origin.scheme() == "https" {
            "wss"
        } else {
            "ws"
        })
        .map_err(|_| t("bad_url"))?;
        let mut req = url
            .as_str()
            .into_client_request()
            .map_err(|_| t("bad_url"))?;
        let headers = req.headers_mut();
        let mut auth = HeaderValue::from_str(&format!("Bearer {}", self.token))
            .map_err(|_| t("invalid_token"))?;
        auth.set_sensitive(true);
        headers.insert(header::AUTHORIZATION, auth);
        headers.insert(
            header::ORIGIN,
            HeaderValue::from_str(self.host()).map_err(|_| t("bad_url"))?,
        );
        headers.insert(
            header::USER_AGENT,
            HeaderValue::from_static(concat!("litepod-cli/", env!("CARGO_PKG_VERSION"))),
        );
        let (socket, _) = timeout(Duration::from_secs(15), connect_async(req))
            .await
            .map_err(|_| t("timeout"))?
            .map_err(|_| t("socket_error"))?;
        Ok(Shell(socket))
    }
}

impl Shell {
    pub async fn resize(&mut self, cols: u16, rows: u16) -> Result<(), &'static str> {
        let data = format!(r#"{{"type":"resize","cols":{cols},"rows":{rows}}}"#);
        self.0
            .send(Message::Text(data.into()))
            .await
            .map_err(|_| t("socket_error"))
    }
    pub async fn send(&mut self, data: Vec<u8>) -> Result<(), &'static str> {
        self.0
            .send(Message::Binary(data.into()))
            .await
            .map_err(|_| t("socket_error"))
    }
    pub async fn read(&mut self) -> Result<Option<Vec<u8>>, &'static str> {
        loop {
            match self.0.next().await {
                Some(Ok(Message::Binary(data))) => return Ok(Some(data.to_vec())),
                Some(Ok(Message::Close(_))) | None => return Ok(None),
                Some(Ok(Message::Text(_))) => return Err(t("shell_failed")),
                Some(Err(_)) => return Err(t("socket_error")),
                _ => {}
            }
        }
    }
    pub async fn close(&mut self) {
        let _ = self.0.close(None).await;
    }
}
