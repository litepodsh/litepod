use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    process::Command,
    thread,
};

fn instance(path: &'static str, reply: &'static str) -> (String, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let task = thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        let mut lines = BufReader::new(&socket).lines().map(Result::unwrap);
        assert!(lines.next().unwrap().contains(path));
        let headers = lines
            .take_while(|l| !l.is_empty())
            .collect::<Vec<_>>()
            .join("\n")
            .to_lowercase();
        assert!(headers.contains("user-agent: litepod-cli/"));
        if path.starts_with("GET") {
            assert!(headers.contains("authorization: bearer pat-canary"));
        } else {
            assert!(!headers.contains("authorization:"));
        }
        write!(socket, "HTTP/1.1 {reply}\r\nConnection: close\r\n\r\n").unwrap();
    });
    (origin, task)
}

#[test]
fn auth_old_server() {
    let (url, task) = instance("POST /oauth/cli/device ", "405 Method Not Allowed");
    let output = Command::new(env!("CARGO_BIN_EXE_litepod"))
        .args(["auth", "login", "--hostname", &url, "--no-browser"])
        .output()
        .unwrap();
    task.join().unwrap();
    assert!(!output.status.success());
    let error = String::from_utf8(output.stderr).unwrap();
    assert!(
        error.contains("405") && error.contains("token personal"),
        "{error}"
    );
}

#[test]
fn auth_secret() {
    let (url, task) = instance("GET /api/v1/auth/me ", "401 Unauthorized");
    let output = Command::new(env!("CARGO_BIN_EXE_litepod"))
        .env("LITEPOD_URL", url)
        .env("LITEPOD_TOKEN", "pat-canary")
        .args(["auth", "status", "--json"])
        .output()
        .unwrap();
    task.join().unwrap();
    assert!(!output.status.success());
    assert!(output.stderr.is_empty());
    let raw = String::from_utf8(output.stdout).unwrap();
    assert!(!raw.contains("pat-canary"));
    let result: serde_json::Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(result["ok"], false);
}
