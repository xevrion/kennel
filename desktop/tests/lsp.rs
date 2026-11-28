// `kennel-desktop lsp` as an editor runs it: the real binary, started with
// pipes for its input and output, against a fake home whose Claude session
// is written by hand. No kennel runs, so opening a session says so.

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};

struct Server {
    child: Child,
    to: ChildStdin,
    from: BufReader<ChildStdout>,
    next: i64,
    heard: Vec<Value>,
}

impl Server {
    fn start(home: &Path) -> Server {
        let mut child = Command::new(env!("CARGO_BIN_EXE_kennel-desktop"))
            .arg("lsp")
            .env("HOME", home)
            .env("USERPROFILE", home)
            .env("CLAUDE_CONFIG_DIR", home.join(".claude"))
            .env("CODEX_HOME", home.join(".codex"))
            .env("KENNEL_STATE_DIR", home.join("state"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let to = child.stdin.take().unwrap();
        let from = BufReader::new(child.stdout.take().unwrap());
        Server {
            child,
            to,
            from,
            next: 0,
            heard: Vec::new(),
        }
    }

    fn write(&mut self, message: Value) {
        let body = message.to_string();
        write!(self.to, "Content-Length: {}\r\n\r\n{body}", body.len()).unwrap();
        self.to.flush().unwrap();
    }

    fn read(&mut self) -> Value {
        let mut length = 0;
        loop {
            let mut line = String::new();
            assert!(
                self.from.read_line(&mut line).unwrap() > 0,
                "the server stopped"
            );
            let line = line.trim_end();
            if line.is_empty() {
                break;
            }
            if let Some(n) = line.strip_prefix("Content-Length: ") {
                length = n.parse().unwrap();
            }
        }
        let mut body = vec![0; length];
        self.from.read_exact(&mut body).unwrap();
        serde_json::from_slice(&body).unwrap()
    }

    fn ask(&mut self, method: &str, params: Value) -> Value {
        self.next += 1;
        let id = self.next;
        self.write(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        loop {
            let message = self.read();
            if message["id"] == json!(id) && message.get("method").is_none() {
                return message;
            }
            self.heard.push(message);
        }
    }

    fn notify(&mut self, method: &str, params: Value) {
        self.write(json!({"jsonrpc": "2.0", "method": method, "params": params}));
    }
}

// As an editor writes it: `/` between names, and on Windows a slash before
// the drive (`file:///C:/a`).
fn uri(path: &Path) -> String {
    let names: Vec<String> = (path.components())
        .filter(|c| !matches!(c, std::path::Component::RootDir))
        .map(|c| c.as_os_str().to_string_lossy().replace(' ', "%20"))
        .collect();
    format!("file:///{}", names.join("/"))
}

#[test]
fn an_editor_hears_who_wrote_a_line_over_the_servers_pipes() {
    let dir = tempfile::tempdir().unwrap();
    // The platform's canonical, not std's, which on Windows writes the
    // `\\?\` no transcript has.
    let home = kennel::platform::canonical(dir.path());
    let api = home.join("api");
    fs::create_dir_all(&api).unwrap();
    let file = api.join("lib.rs");
    let content = "fn serve() {\n    listen();\n}\n";
    fs::write(&file, content).unwrap();
    let project = home
        .join(".claude/projects")
        .join(kennel::sessions::project_name(&api));
    fs::create_dir_all(&project).unwrap();
    let lines = [
        json!({"type": "user", "timestamp": "2026-11-10T10:00:00.000Z", "cwd": api,
            "message": {"role": "user", "content": "start the server"}}),
        json!({"type": "assistant", "timestamp": "2026-11-10T10:00:01.000Z", "cwd": api,
            "message": {"role": "assistant", "content": [{"type": "tool_use", "id": "w1",
                "name": "Write", "input": {"file_path": file, "content": content}}]}}),
        json!({"type": "user", "timestamp": "2026-11-10T10:00:02.000Z", "message": {"role": "user",
            "content": [{"type": "tool_result", "tool_use_id": "w1", "content": "ok"}]},
            "toolUseResult": {"type": "create", "filePath": file, "content": content,
                "structuredPatch": [], "originalFile": null}}),
    ];
    let text: Vec<String> = lines.iter().map(Value::to_string).collect();
    fs::write(project.join("cccc-0001.jsonl"), text.join("\n") + "\n").unwrap();

    let mut server = Server::start(&home);
    let init = server.ask(
        "initialize",
        json!({"processId": null, "rootUri": uri(&api), "capabilities": {}}),
    );
    assert_eq!(init["result"]["serverInfo"]["name"], "kennel");
    server.notify("initialized", json!({}));
    server.notify(
        "textDocument/didOpen",
        json!({"textDocument": {"uri": uri(&file), "languageId": "rust", "version": 1, "text": content}}),
    );
    let mut said = String::new();
    for _ in 0..500 {
        let hover = server.ask(
            "textDocument/hover",
            json!({"textDocument": {"uri": uri(&file)}, "position": {"line": 1, "character": 4}}),
        );
        said = hover["result"]["contents"]["value"]
            .as_str()
            .unwrap_or("")
            .to_string();
        if !said.contains("reading your sessions") {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    assert!(said.starts_with("**claude** wrote this"), "{said}");
    assert!(said.contains("You asked: start the server"), "{said}");

    let lenses = server.ask(
        "textDocument/codeLens",
        json!({"textDocument": {"uri": uri(&file)}}),
    );
    let command = lenses["result"][0]["command"].clone();
    assert_eq!(command["command"], "kennel.open");
    server.ask(
        "workspace/executeCommand",
        json!({"command": "kennel.open", "arguments": command["arguments"]}),
    );
    let shown = server.heard.last().unwrap();
    assert_eq!(shown["method"], "window/showMessage");
    let message = shown["params"]["message"].as_str().unwrap();
    assert!(message.starts_with("kennel is not running."), "{message}");

    assert_eq!(server.ask("shutdown", Value::Null)["result"], Value::Null);
    server.notify("exit", Value::Null);
    assert!(server.child.wait().unwrap().success());
}
