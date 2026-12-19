use std::io::{self, Write};
use std::path::Path;

use futures_util::{Stream, StreamExt, TryStreamExt};
use podman_api::opts::{ImageBuildOpts, ImageBuildOptsBuilder};
use tokio_util::{
    codec::{FramedRead, LinesCodec},
    io::{ReaderStream, StreamReader, SyncIoBridge},
};

fn archive(repo: &Path, writer: impl Write) -> io::Result<()> {
    let mut tar = tar::Builder::new(io::BufWriter::with_capacity(64 * 1024, writer));
    tar.follow_symlinks(false);
    for entry in std::fs::read_dir(repo)? {
        let entry = entry?;
        let name = entry.file_name();
        // Match SSH builds: keep clone metadata out of COPY and its cache key.
        if name == ".git" {
            continue;
        }
        if entry.file_type()?.is_dir() {
            tar.append_dir_all(name, entry.path())?;
        } else {
            tar.append_path_with_name(entry.path(), name)?;
        }
    }
    tar.into_inner()?.flush()
}

// podman-api 0.11 builds a complete gzip Vec on the calling thread before sending.
fn context(repo: String) -> reqwest::Body {
    let (reader, writer) = tokio::io::duplex(256 * 1024);
    let task =
        tokio::task::spawn_blocking(move || archive(Path::new(&repo), SyncIoBridge::new(writer)));
    let chunks = ReaderStream::with_capacity(reader, 64 * 1024);
    // A failed tar must abort the request, never signal a successful EOF.
    reqwest::Body::wrap_stream(chunks.chain(futures_util::stream::once(async move {
        task.await.map_err(io::Error::other)??;
        Ok(bytes::Bytes::new())
    })))
}

pub(super) fn options(
    repo: &Path,
    file: &str,
    tag: String,
    args: Vec<(String, String)>,
) -> ImageBuildOptsBuilder {
    // Buildah can reuse a LABEL expanded from an old ARG when the input changes.
    ImageBuildOpts::builder(repo.to_string_lossy().into_owned())
        .dockerfile(file)
        .tag(tag)
        .force_rm(true)
        .layers(args.is_empty())
        .no_cache(!args.is_empty())
        .build_args(args)
}

pub(super) async fn build(
    socket: &str,
    options: &ImageBuildOpts,
) -> Result<impl Stream<Item = Result<String, String>> + Unpin + use<>, String> {
    let mut client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none());
    let base = if let Some(path) = socket.strip_prefix("unix://") {
        client = client.unix_socket(path);
        "http://localhost".to_owned()
    } else {
        socket.replacen("tcp://", "http://", 1)
    };
    let endpoint = podman_api::LATEST_API_VERSION.make_endpoint("/libpod/build");
    let query = options.serialize().ok_or("Missing build options")?;
    // The query contains build arguments. Never include it in logs or errors.
    let response = client
        .build()
        .map_err(|e| e.to_string())?
        .post(format!("{base}{endpoint}?{query}"))
        // Without an explicit format, Podman 6.1 writes OCI layers but misses them on lookup.
        .query(&[("outputformat", "application/vnd.oci.image.manifest.v1+json")])
        .header("Content-Type", "application/x-tar")
        .body(context(options.path().clone()))
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|e| e.without_url().to_string())?;
    let reader = StreamReader::new(
        response
            .bytes_stream()
            .map_err(|e| io::Error::other(e.without_url())),
    );
    Ok(
        FramedRead::new(reader, LinesCodec::new_with_max_length(1024 * 1024)).map(|line| {
            let line = line.map_err(|e| e.to_string())?;
            let event: serde_json::Value =
                serde_json::from_str(&line).map_err(|e| e.to_string())?;
            if let Some(error) = event["error"].as_str() {
                return Err(crate::deployment::log_filter::truncate_line(error));
            }
            event["stream"]
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| "Unexpected Podman build response".into())
        }),
    )
}

#[cfg(test)]
mod tests {
    use futures_util::StreamExt;
    use podman_api::{Podman, opts::ImageBuildOpts};

    #[test]
    fn context_excludes_clone_metadata_and_preserves_symlinks() {
        let dir = std::env::temp_dir().join(format!("litepod-context-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        std::fs::write(dir.join(".git/config"), "private").unwrap();
        std::os::unix::fs::symlink(".git/config", dir.join("link")).unwrap();
        let mut bytes = Vec::new();
        super::archive(&dir, &mut bytes).unwrap();
        std::fs::remove_dir_all(dir).unwrap();
        let mut tar = tar::Archive::new(&bytes[..]);
        let mut entries = tar.entries().unwrap();
        let link = entries.next().unwrap().unwrap();
        assert!(link.header().entry_type().is_symlink());
        assert_eq!(link.size(), 0);
        assert!(entries.next().is_none());
    }

    #[tokio::test]
    async fn connection_errors_omit_build_arguments() {
        let opts = ImageBuildOpts::builder("missing")
            .build_args([("TOKEN", "must-stay-private")])
            .build();
        let error = super::build("unix:///missing/litepod.sock", &opts)
            .await
            .err()
            .unwrap();
        assert!(!error.contains("must-stay-private"));
    }

    #[tokio::test]
    #[ignore = "requires PODMAN_SOCKET and a local Podman engine"]
    async fn local_containerfile_build() {
        let socket = std::env::var("PODMAN_SOCKET").unwrap();
        let podman = Podman::new(&socket).unwrap();
        let name = format!("localhost/litepod-test-{}", uuid::Uuid::now_v7());
        let dir = std::env::temp_dir().join(name.trim_start_matches("localhost/"));
        std::fs::create_dir(&dir).unwrap();
        let file = dir.join("Containerfile");
        std::fs::write(&file, "FROM scratch\nCOPY data /data\n").unwrap();
        std::fs::write(dir.join("data"), &name).unwrap();
        let images = podman.images();
        let image = images.get(&name);
        let run = async |args| {
            let opts = super::options(&dir, "Containerfile", name.clone(), args)
                .memory(512 * 1024 * 1024)
                .memswap(512 * 1024 * 1024)
                .build();
            let mut build = super::build(&socket, &opts).await?;
            let mut log = String::new();
            while let Some(chunk) = build.next().await {
                log.push_str(&chunk?);
            }
            Ok::<_, String>(log)
        };
        run(vec![]).await.unwrap();
        let initial = image.inspect().await.unwrap().id.unwrap();
        let second = run(vec![]).await.unwrap();
        let cached = image.inspect().await.unwrap().id.unwrap();
        std::fs::write(dir.join("data"), format!("{name}-changed")).unwrap();
        run(vec![]).await.unwrap();
        let rebuilt = image.inspect().await.unwrap().id.unwrap();
        std::fs::write(&file, "FROM scratch\nCOPY missing /data\n").unwrap();
        let failed = run(vec![]).await;
        image.delete().await.unwrap();
        if initial != rebuilt {
            images.get(&initial).delete().await.unwrap();
        }
        std::fs::write(
            &file,
            "FROM scratch\nARG INPUT\nLABEL test=$INPUT\nCOPY data /data\n",
        )
        .unwrap();
        let mut ids = Vec::new();
        for value in ["first value", "second value"] {
            run(vec![("INPUT".into(), value.into())]).await.unwrap();
            let built = image.inspect().await.unwrap();
            assert_eq!(built.labels.unwrap()["test"], value);
            ids.push(built.id.unwrap());
        }
        for id in ids {
            images.get(&id).delete().await.unwrap();
        }
        std::fs::remove_dir_all(dir).unwrap();
        assert_eq!(initial, cached);
        assert_ne!(cached, rebuilt);
        assert!(second.contains("Using cache"), "{second}");
        assert!(failed.is_err(), "{failed:?}");
    }

    #[tokio::test]
    #[ignore = "benchmark with PODMAN_SOCKET and a fresh process for peak RSS"]
    async fn large_containerfile_context() {
        use std::io::Read;
        let socket = std::env::var("PODMAN_SOCKET").unwrap();
        let name = format!("localhost/litepod-test-{}", uuid::Uuid::now_v7());
        let dir = std::env::temp_dir().join(name.trim_start_matches("localhost/"));
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(
            dir.join("Containerfile"),
            "FROM scratch\nARG INPUT\nLABEL test=$INPUT\nCOPY data /data\n",
        )
        .unwrap();
        std::fs::write(dir.join("data"), &name).unwrap();
        std::io::copy(
            &mut std::fs::File::open("/dev/urandom")
                .unwrap()
                .take(64 * 1024 * 1024),
            &mut std::fs::File::create(dir.join("unused")).unwrap(),
        )
        .unwrap();
        let opts = super::options(
            &dir,
            "Containerfile",
            name.clone(),
            vec![("INPUT".into(), "test value".into())],
        )
        .memory(512 * 1024 * 1024)
        .memswap(512 * 1024 * 1024)
        .build();
        let podman = Podman::new(&socket).unwrap();
        let start = std::time::Instant::now();
        let mut build = super::build(&socket, &opts).await.unwrap();
        while let Some(chunk) = build.next().await {
            eprint!("{}", chunk.unwrap());
        }
        eprintln!("build time {:?}", start.elapsed());
        std::fs::remove_dir_all(dir).unwrap();
        let image = podman.images().get(&name);
        let labels = image.inspect().await.unwrap().labels.unwrap();
        image.delete().await.unwrap();
        assert_eq!(labels["test"], "test value");
    }
}
