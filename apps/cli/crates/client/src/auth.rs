use super::{Client, parse_origin, transport};
use keyring::Entry;
use serde::{Deserialize, Serialize};
use std::{env, time::Duration};
use tokio::time::{Instant, sleep, timeout_at};

const KEY_ERROR: &str =
    "No se pudo acceder al llavero. Usa LITEPOD_URL y LITEPOD_TOKEN en esta sesión.";
const LOGIN: &str = "Usa litepod auth login para conectar tu instancia";
const DEVICE_ERROR: &str = "La instancia devolvió una respuesta OAuth inválida";

fn oauth_error(status: reqwest::StatusCode) -> &'static str {
    match status.as_u16() {
        404 => {
            "HTTP 404 · Falta la ruta OAuth de la CLI. Actualiza la instancia o usa un token personal."
        }
        405 => {
            "HTTP 405 · La instancia no acepta OAuth de la CLI. Actualiza el servidor o usa un token personal."
        }
        401 | 403 => "El servidor rechazó el acceso a OAuth. Revisa los permisos y el proxy.",
        429 => "Demasiados intentos. Espera antes de volver a conectar.",
        300..=399 => "El servidor redirige OAuth. Usa la URL final del panel.",
        500..=599 => "Error del servidor al procesar OAuth. Revisa los logs de Litepod.",
        _ => DEVICE_ERROR,
    }
}

fn network_error(err: reqwest::Error) -> &'static str {
    if err.is_timeout() {
        "La instancia no respondió a tiempo"
    } else {
        "No se pudo conectar. Revisa el dominio, el puerto y el certificado TLS."
    }
}

fn key(host: &str) -> Result<Entry, &'static str> {
    Entry::new("litepod-cli", host).map_err(|_| KEY_ERROR)
}

pub fn origin(host: &str) -> Result<String, &'static str> {
    let value = host.trim();
    let url = if value.contains("://") {
        parse_origin(value)?
    } else {
        parse_origin(&format!("https://{value}"))?
    };
    Ok(url.origin().ascii_serialization())
}

fn selected(host: Option<&str>) -> Result<String, &'static str> {
    match host {
        Some(host) => origin(host),
        None => key("active")?.get_password().map_err(|_| LOGIN),
    }
}

#[derive(Deserialize, Serialize)]
pub struct Identity {
    pub user_id: String,
    pub email: String,
    pub name: String,
}

impl Client {
    pub fn load(host: Option<&str>) -> Result<Self, &'static str> {
        if env::var_os("LITEPOD_URL").is_some() || env::var_os("LITEPOD_TOKEN").is_some() {
            let client = Self::from_env()?;
            if let Some(host) = host
                && origin(host)? != client.host()
            {
                return Err("El host seleccionado no coincide con LITEPOD_URL");
            }
            return Ok(client);
        }
        Self::saved(host)
    }

    pub fn saved(host: Option<&str>) -> Result<Self, &'static str> {
        let url = selected(host)?;
        let token = key(&url)?.get_password().map_err(|_| LOGIN)?;
        Self::new(&url, token)
    }

    pub async fn identity(&self) -> Result<Identity, &'static str> {
        self.get(&["auth", "me"]).await
    }

    pub async fn save(&self) -> Result<Identity, &'static str> {
        let identity = self.identity().await?;
        key(self.host())?
            .set_password(&self.token)
            .map_err(|_| KEY_ERROR)?;
        key("active")?
            .set_password(self.host())
            .map_err(|_| KEY_ERROR)?;
        Ok(identity)
    }

    pub fn logout(host: Option<&str>) -> Result<String, &'static str> {
        let url = selected(host)?;
        key(&url)?.delete_credential().map_err(|_| KEY_ERROR)?;
        let active = key("active")?;
        if active.get_password().ok().as_deref() == Some(&url) {
            active.delete_credential().map_err(|_| KEY_ERROR)?;
        }
        Ok(url)
    }
}

#[derive(Deserialize)]
struct Grant {
    device_code: String,
    user_code: String,
    verification_uri: String,
    expires_in: u64,
    interval: u64,
}

pub struct DeviceLogin {
    origin: String,
    grant: Grant,
    expires: Instant,
    http: reqwest::Client,
}

impl DeviceLogin {
    pub async fn start(host: &str) -> Result<Self, &'static str> {
        let origin = origin(host)?;
        let http = transport()?;
        let response = http
            .post(format!("{origin}/oauth/cli/device"))
            .form(&[("client_id", "litepod-cli")])
            .send()
            .await
            .map_err(network_error)?;
        if !response.status().is_success() {
            return Err(oauth_error(response.status()));
        }
        let grant: Grant = response.json().await.map_err(|_| DEVICE_ERROR)?;
        let code = grant.user_code.replace('-', "");
        if grant.verification_uri != format!("{origin}/cli/activate")
            || code.len() != 10
            || !code.bytes().all(|c| c.is_ascii_hexdigit())
            || grant.user_code.len() != 11
            || grant.user_code.as_bytes()[5] != b'-'
            || grant.device_code.is_empty()
        {
            return Err("La instancia devolvió una solicitud OAuth inválida");
        }
        let expires = Instant::now() + Duration::from_secs(grant.expires_in.min(600));
        Ok(Self {
            origin,
            grant,
            expires,
            http,
        })
    }

    pub fn instructions(&self) -> String {
        format!(
            "{}   ·   {}",
            self.grant.verification_uri, self.grant.user_code
        )
    }

    pub fn open(&self) {
        // The URL is also displayed so login works over SSH or without a browser.
        let _ = webbrowser::open(&self.grant.verification_uri);
    }

    pub async fn wait(self) -> Result<Client, &'static str> {
        #[derive(Deserialize)]
        struct Reply {
            access_token: Option<String>,
            error: Option<String>,
        }
        let mut interval = self.grant.interval.clamp(5, 600);
        timeout_at(self.expires, async {
            loop {
                sleep(Duration::from_secs(interval)).await;
                let request = self
                    .http
                    .post(format!("{}/oauth/cli/token", self.origin))
                    .form(&[
                        ("client_id", "litepod-cli"),
                        ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
                        ("device_code", &self.grant.device_code),
                    ]);
                let response = match request.send().await {
                    Ok(response) => response,
                    Err(err) if err.is_timeout() => {
                        interval *= 2;
                        continue;
                    }
                    Err(err) => return Err(network_error(err)),
                };
                let success = response.status().is_success();
                if !success && response.status() != reqwest::StatusCode::BAD_REQUEST {
                    return Err(oauth_error(response.status()));
                }
                let reply: Reply = response.json().await.map_err(|_| DEVICE_ERROR)?;
                match reply.error.as_deref() {
                    Some("authorization_pending") => continue,
                    Some("slow_down") => interval += 5,
                    Some("access_denied") => return Err("Acceso rechazado"),
                    Some("expired_token") => return Err("Código caducado"),
                    None if success => {
                        return Client::new(&self.origin, reply.access_token.ok_or(DEVICE_ERROR)?);
                    }
                    _ => return Err(DEVICE_ERROR),
                }
            }
        })
        .await
        .map_err(|_| "Código caducado")?
    }
}
