pub mod auth;

use std::{env, time::Duration};

use reqwest::{Url, redirect::Policy};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

#[derive(Clone, Deserialize, Serialize)]
pub struct Resource {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Environment {
    pub id: String,
    pub name: String,
    pub is_production: bool,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct App {
    pub application: Resource,
    pub project: Resource,
    pub environment: Environment,
    pub status: String,
    pub deployed_at: Option<i64>,
    #[serde(default)]
    pub domains: Vec<Domain>,
    pub containers: Option<Containers>,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Domain {
    pub url: String,
    pub is_primary: bool,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Containers {
    pub running: i64,
    pub total: i64,
}

#[derive(Deserialize)]
pub struct Stats {
    pub application_id: String,
    pub cpu_percent: Option<f64>,
    pub mem_usage_bytes: Option<u64>,
    pub mem_limit_bytes: Option<u64>,
}

#[derive(Deserialize)]
pub struct Run {
    pub id: String,
    pub status: String,
    pub started_at: i64,
    pub duration_ms: Option<i64>,
    pub commit_message: Option<String>,
    pub branch: Option<String>,
    pub triggered_by: Option<String>,
    pub actor: Option<Resource>,
    #[serde(default)]
    pub from_cli: bool,
    pub last_error: Option<String>,
}

#[derive(Deserialize)]
pub struct Build {
    #[serde(flatten)]
    pub run: Run,
    #[serde(default)]
    pub steps: Vec<Step>,
    pub logs: Vec<LogLine>,
}

#[derive(Deserialize)]
pub struct Step {
    pub name: String,
    pub status: String,
}

#[derive(Deserialize)]
pub struct Logs {
    pub lines: Vec<LogLine>,
}

#[derive(Deserialize)]
pub struct LogLine {
    #[serde(alias = "message")]
    pub text: String,
    pub level: Option<String>,
    pub ts: Option<String>,
}

impl App {
    fn path<'a>(&'a self, org: &'a str) -> Vec<&'a str> {
        vec!["organizations", org, "projects", &self.project.id, "environments",
             &self.environment.id, "applications", &self.application.id]
    }
}

#[derive(Deserialize)]
struct Response<T> {
    data: T,
}

#[derive(Clone)]
pub struct Client {
    http: reqwest::Client,
    origin: Url,
    token: String,
}

fn transport() -> Result<reqwest::Client, &'static str> {
    reqwest::Client::builder()
        .user_agent(concat!("litepod-cli/", env!("CARGO_PKG_VERSION")))
        .redirect(Policy::none())
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|_| "No se pudo inicializar el cliente HTTP")
}

impl Client {
    pub fn from_env() -> Result<Self, &'static str> {
        let url = env::var("LITEPOD_URL").map_err(|_| "Falta LITEPOD_URL")?;
        Self::new(&url, env::var("LITEPOD_TOKEN").unwrap_or_default())
    }

    pub fn new(url: &str, token: String) -> Result<Self, &'static str> {
        if token.trim().is_empty() {
            return Err("Falta LITEPOD_TOKEN");
        }
        Ok(Self {
            origin: parse_origin(url)?,
            token,
            http: transport()?,
        })
    }

    pub fn host(&self) -> &str {
        self.origin.as_str().trim_end_matches('/')
    }

    async fn get<T: DeserializeOwned>(&self, path: &[&str]) -> Result<T, &'static str> {
        if path.iter().any(|part| matches!(*part, "" | "." | "..")) {
            return Err("ID de recurso inválido");
        }
        let mut url = self.origin.clone();
        url.path_segments_mut()
            .unwrap()
            .extend(["api", "v1"])
            .extend(path);
        let response = self
            .http
            .get(url)
            .bearer_auth(&self.token)
            .send()
            .await
            .map_err(|_| "No se pudo conectar con la instancia")?;
        match response.status().as_u16() {
            200 => response
                .json::<Response<T>>()
                .await
                .map(|body| body.data)
                .map_err(|_| "Respuesta incompatible con Litepod"),
            401 => Err("Token inválido o caducado"),
            403 => Err("Permisos insuficientes"),
            _ => Err("La instancia no pudo atender la solicitud"),
        }
    }

    pub async fn organizations(&self) -> Result<Vec<Resource>, &'static str> {
        self.get(&["organizations"]).await
    }

    pub async fn apps(&self, organization: &str) -> Result<Vec<App>, &'static str> {
        self.get(&["organizations", organization, "apps", "summary"])
            .await
    }
    pub async fn stats(&self, org: &str) -> Result<Vec<Stats>, &'static str> {
        self.get(&["organizations", org, "applications-stats"]).await
    }

    pub async fn runs(&self, org: &str, app: &App) -> Result<Vec<Run>, &'static str> {
        let mut path = app.path(org);
        path.push("deployment-runs");
        self.get(&path).await
    }

    pub async fn build(&self, org: &str, app: &App, id: &str) -> Result<Build, &'static str> {
        let mut path = app.path(org);
        path.extend(["deployment-runs", id]);
        self.get(&path).await
    }

    pub async fn logs(&self, org: &str, app: &App) -> Result<Logs, &'static str> {
        let mut path = app.path(org);
        path.push("logs");
        self.get(&path).await
    }
}

fn parse_origin(input: &str) -> Result<Url, &'static str> {
    let url = Url::parse(input).map_err(|_| "URL de Litepod inválida")?;
    let local = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    if !(url.scheme() == "https" || url.scheme() == "http" && local)
        || !url.username().is_empty()
        || url.password().is_some()
        || url.path() != "/"
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("Usa el origen HTTPS del panel, sin credenciales ni ruta");
    }
    Ok(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auth_origin() {
        assert!(parse_origin("https://panel.example:8443").is_ok());
        assert!(parse_origin("http://localhost:8080").is_ok());
        for url in [
            "http://panel.example",
            "https://user@panel.example",
            "https://panel.example/other",
            "file:///",
        ] {
            assert!(parse_origin(url).is_err());
        }
    }
}
