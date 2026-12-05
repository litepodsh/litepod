//! gRPC transport for the template catalog (`templates.v1.CatalogService`).
//!
//! The catalog serves the same data over gRPC and REST. `CatalogClient` tries
//! gRPC first when `TEMPLATES_CATALOG_GRPC_URL` is set and falls back to REST
//! when it fails, so REST stays the source of truth for the shape of
//! `CatalogTemplate`.
//!
//! The messages below are written by hand instead of generated, so the build
//! needs no `protoc`. They mirror `proto/templates/v1/catalog.proto` in the
//! templates repository; keep the field numbers in sync with it.

use std::{
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use tonic::{
    Code, Request, Status,
    codegen::http::uri::PathAndQuery,
    transport::{Channel, ClientTlsConfig, Endpoint},
};
use tonic_prost::ProstCodec;

use super::catalog::{CatalogFile, CatalogIcon, CatalogPort, CatalogTemplate};

#[derive(Clone, PartialEq, prost::Message)]
pub struct ListTemplatesRequest {
    #[prost(string, tag = "1")]
    pub query: String,
    #[prost(string, repeated, tag = "2")]
    pub category: Vec<String>,
    #[prost(string, repeated, tag = "3")]
    pub arch: Vec<String>,
    /// 0 means no limit.
    #[prost(uint32, tag = "4")]
    pub limit: u32,
    #[prost(string, repeated, tag = "5")]
    pub features: Vec<String>,
}

#[derive(Clone, PartialEq, prost::Message)]
pub struct ListTemplatesResponse {
    #[prost(message, repeated, tag = "1")]
    pub templates: Vec<Template>,
}

#[derive(Clone, PartialEq, prost::Message)]
pub struct GetTemplateRequest {
    #[prost(string, tag = "1")]
    pub id: String,
    #[prost(string, repeated, tag = "2")]
    pub features: Vec<String>,
}

#[derive(Clone, PartialEq, prost::Message)]
pub struct Port {
    #[prost(uint32, tag = "1")]
    pub container: u32,
    #[prost(string, optional, tag = "2")]
    pub description: Option<String>,
    #[prost(bool, optional, tag = "3")]
    pub primary: Option<bool>,
    #[prost(string, optional, tag = "4")]
    pub service: Option<String>,
}

#[derive(Clone, PartialEq, prost::Message)]
pub struct Icon {
    #[prost(string, tag = "1")]
    pub path: String,
    #[prost(string, optional, tag = "2")]
    pub content_type: Option<String>,
}

#[derive(Clone, PartialEq, prost::Message)]
pub struct Template {
    #[prost(string, tag = "1")]
    pub id: String,
    #[prost(string, tag = "2")]
    pub name: String,
    #[prost(string, tag = "3")]
    pub description: String,
    #[prost(string, tag = "4")]
    pub version: String,
    #[prost(string, optional, tag = "5")]
    pub app_version: Option<String>,
    #[prost(string, repeated, tag = "6")]
    pub categories: Vec<String>,
    #[prost(string, repeated, tag = "7")]
    pub tags: Vec<String>,
    #[prost(string, repeated, tag = "8")]
    pub platforms: Vec<String>,
    #[prost(message, optional, tag = "9")]
    pub icon: Option<Icon>,
    #[prost(string, optional, tag = "10")]
    pub website: Option<String>,
    #[prost(string, optional, tag = "11")]
    pub docs: Option<String>,
    #[prost(string, optional, tag = "12")]
    pub source: Option<String>,
    #[prost(string, optional, tag = "13")]
    pub license: Option<String>,
    #[prost(message, repeated, tag = "14")]
    pub ports: Vec<Port>,
    #[prost(bool, tag = "15")]
    pub requires_https: bool,
    #[prost(bool, tag = "16")]
    pub url_persisted: bool,
    #[prost(string, tag = "17")]
    pub ui: String,
}

#[derive(Clone, PartialEq, prost::Message)]
pub struct File {
    #[prost(string, tag = "1")]
    pub filename: String,
    #[prost(string, tag = "2")]
    pub content: String,
}

#[derive(Clone, PartialEq, prost::Message)]
pub struct TemplateDetail {
    #[prost(message, optional, tag = "1")]
    pub template: Option<Template>,
    #[prost(message, optional, tag = "2")]
    pub manifest: Option<File>,
    #[prost(message, optional, tag = "3")]
    pub compose: Option<File>,
    #[prost(message, optional, tag = "4")]
    pub env: Option<File>,
    #[prost(message, optional, tag = "5")]
    pub setup: Option<File>,
}

const LIST_PATH: &str = "/templates.v1.CatalogService/ListTemplates";
const GET_PATH: &str = "/templates.v1.CatalogService/GetTemplate";
/// An unreachable endpoint should cost the REST fallback little, not the 10s
/// the REST client allows.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);
/// After a transport failure gRPC is skipped for this long, so a catalog
/// without gRPC does not add a failed attempt to every call.
const COOL_DOWN: Duration = Duration::from_secs(60);

/// The gRPC endpoint, or `None` when it is not configured (REST only).
/// Built once and connected lazily on first use; the HTTP/2 connection is then
/// reused by every call.
static CHANNEL: LazyLock<Option<Channel>> = LazyLock::new(|| {
    let url = std::env::var("TEMPLATES_CATALOG_GRPC_URL").ok()?;
    let url = url.trim().trim_end_matches('/');
    if url.is_empty() {
        return None;
    }
    match endpoint(url) {
        Ok(endpoint) => Some(endpoint.connect_lazy()),
        Err(error) => {
            tracing::warn!(%error, catalog_grpc_url = %url, "Invalid TEMPLATES_CATALOG_GRPC_URL; using REST only");
            None
        }
    }
});

static DOWN_UNTIL: Mutex<Option<Instant>> = Mutex::new(None);

fn endpoint(url: &str) -> Result<Endpoint, tonic::transport::Error> {
    let endpoint = Endpoint::from_shared(url.to_owned())?
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(REQUEST_TIMEOUT);
    if url.starts_with("https://") {
        endpoint.tls_config(ClientTlsConfig::new().with_webpki_roots())
    } else {
        Ok(endpoint)
    }
}

/// The channel to use for this call, unless gRPC is off or cooling down.
fn channel() -> Option<Channel> {
    let channel = CHANNEL.as_ref()?;
    let mut down = DOWN_UNTIL.lock().unwrap();
    match *down {
        Some(until) if Instant::now() < until => None,
        Some(_) => {
            *down = None;
            Some(channel.clone())
        }
        None => Some(channel.clone()),
    }
}

/// Records a failed call. Answers about the request itself (not found, bad
/// argument, rate limited) say the server works, so they do not trip the
/// cool-down; anything else does.
fn failed(status: &Status) {
    if !matches!(
        status.code(),
        Code::NotFound | Code::InvalidArgument | Code::ResourceExhausted
    ) {
        *DOWN_UNTIL.lock().unwrap() = Some(Instant::now() + COOL_DOWN);
    }
}

async fn unary<Req, Res>(
    channel: Channel,
    path: &'static str,
    request: Req,
    max_bytes: usize,
) -> Result<Res, Status>
where
    Req: prost::Message + Send + Sync + 'static,
    Res: prost::Message + Default + Send + Sync + 'static,
{
    let mut client = tonic::client::Grpc::new(channel).max_decoding_message_size(max_bytes);
    client
        .ready()
        .await
        .map_err(|error| Status::unavailable(error.to_string()))?;
    let response = client
        .unary(
            Request::new(request),
            PathAndQuery::from_static(path),
            ProstCodec::<Req, Res>::default(),
        )
        .await;
    response.map(tonic::Response::into_inner)
}

/// `ListTemplates` over gRPC. `None` means "use REST": gRPC is not configured,
/// is cooling down, or this call failed.
pub(super) async fn list(
    request: ListTemplatesRequest,
    max_bytes: usize,
) -> Option<Vec<CatalogTemplate>> {
    let channel = channel()?;
    match unary::<_, ListTemplatesResponse>(channel, LIST_PATH, request, max_bytes).await {
        Ok(response) => Some(response.templates.into_iter().map(template).collect()),
        Err(status) => {
            tracing::warn!(code = ?status.code(), message = %status.message(), "Catalog gRPC ListTemplates failed; falling back to REST");
            failed(&status);
            None
        }
    }
}

/// `GetTemplate` over gRPC; `None` means "use REST", as in [`list`].
pub(super) async fn get(request: GetTemplateRequest, max_bytes: usize) -> Option<CatalogTemplate> {
    let channel = channel()?;
    match unary::<_, TemplateDetail>(channel, GET_PATH, request, max_bytes).await {
        Ok(detail) => detail_template(detail),
        Err(status) => {
            tracing::warn!(code = ?status.code(), message = %status.message(), "Catalog gRPC GetTemplate failed; falling back to REST");
            failed(&status);
            None
        }
    }
}

/// The REST shape of a gRPC template.
fn template(template: Template) -> CatalogTemplate {
    CatalogTemplate {
        id: template.id,
        name: template.name,
        description: template.description,
        version: template.version,
        categories: template.categories,
        tags: template.tags,
        platforms: template.platforms,
        ports: template
            .ports
            .into_iter()
            .filter_map(|port| {
                Some(CatalogPort {
                    container: u16::try_from(port.container).ok()?,
                    description: port.description.unwrap_or_default(),
                    primary: port.primary.unwrap_or(false),
                    service: port.service,
                })
            })
            .collect(),
        icon: template.icon.map(|icon| CatalogIcon { path: icon.path }),
        ui: Some(template.ui).filter(|ui| !ui.is_empty()),
        website: template.website,
        docs: template.docs,
        source: template.source,
        license: template.license,
        manifest: None,
        compose: None,
        env: None,
        setup: None,
        requires_https: template.requires_https,
        url_persisted: template.url_persisted,
    }
}

/// gRPC sends file contents as plain text; REST sends base64, which is what
/// `decode` reads. Re-encoding keeps one `CatalogTemplate` for both transports.
fn file(file: File) -> CatalogFile {
    CatalogFile {
        filename: file.filename,
        content: STANDARD.encode(file.content),
    }
}

fn detail_template(detail: TemplateDetail) -> Option<CatalogTemplate> {
    let mut found = template(detail.template?);
    found.manifest = detail.manifest.map(file);
    found.compose = detail.compose.map(file);
    found.env = detail.env.map(file);
    found.setup = detail.setup.map(file);
    Some(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_grpc_template_reads_like_a_rest_one() {
        let detail = TemplateDetail {
            template: Some(Template {
                id: "mailpit".into(),
                name: "Mailpit".into(),
                description: "Email testing".into(),
                version: "1".into(),
                categories: vec!["email".into()],
                ports: vec![
                    Port {
                        container: 8025,
                        description: Some("UI".into()),
                        primary: Some(true),
                        service: None,
                    },
                    Port {
                        container: 70_000,
                        ..Default::default()
                    },
                ],
                icon: Some(Icon {
                    path: "/api/v1/templates/mailpit/icon".into(),
                    content_type: None,
                }),
                ui: String::new(),
                requires_https: true,
                ..Default::default()
            }),
            compose: Some(File {
                filename: "compose.yml".into(),
                content: "services: {}\n".into(),
            }),
            ..Default::default()
        };

        let found = detail_template(detail).unwrap();
        assert_eq!(found.id, "mailpit");
        assert_eq!(found.ports.len(), 1, "an out-of-range port is dropped");
        assert!(found.ports[0].primary);
        assert_eq!(found.ui, None);
        assert!(found.requires_https);
        assert_eq!(
            found.icon.map(|icon| icon.path).as_deref(),
            Some("/api/v1/templates/mailpit/icon")
        );
        let compose = found.compose.unwrap();
        assert_eq!(STANDARD.decode(compose.content).unwrap(), b"services: {}\n");
        assert!(found.manifest.is_none());
    }

    #[test]
    fn a_detail_without_a_template_falls_back() {
        assert!(detail_template(TemplateDetail::default()).is_none());
    }

    /// A running catalog, when `TEMPLATES_CATALOG_GRPC_URL` points at one:
    /// both RPCs answer over gRPC (no REST fallback involved).
    #[tokio::test]
    #[ignore = "needs a catalog serving gRPC"]
    async fn the_catalog_answers_over_grpc() {
        let request = ListTemplatesRequest {
            query: "mail".into(),
            limit: 5,
            features: vec!["domain-markers".into(), "host-network".into()],
            ..Default::default()
        };
        let templates = list(request, 1024 * 1024)
            .await
            .expect("gRPC ListTemplates");
        assert!(!templates.is_empty());

        let id = templates[0].id.clone();
        let found = get(
            GetTemplateRequest {
                id: id.clone(),
                features: vec!["domain-markers".into(), "host-network".into()],
            },
            1024 * 1024,
        )
        .await
        .expect("gRPC GetTemplate");
        assert_eq!(found.id, id);
        assert!(super::super::catalog::decode(found).is_ok());
    }
}
