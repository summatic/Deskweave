//! Asks the real Codex, with a stand-in for its model that tries everything a secretary must not do.
//! A release of Codex that lets one of them through shows up here.

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{channel, Receiver};
use std::thread;
use std::time::Duration;

use base64::Engine;
use deskweave_lib::agents::{Caller, Request};
use deskweave_lib::attachments::{self, Sent};
use deskweave_lib::evoroute::Agent;
use deskweave_lib::space::{Space, SpaceDirs};
use deskweave_lib::workflows::Choice;
use serde_json::{json, Value};

/// Answers each request with the next item, and passes on what was asked.
fn model(items: Vec<Value>) -> (u16, Receiver<Value>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (sender, asked) = channel();
    thread::spawn(move || {
        let mut items = items.into_iter();
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut head = String::new();
            while reader.read_line(&mut head).unwrap() > 2 {}
            let length = head.lines().find_map(|line| {
                let (name, value) = line.split_once(": ")?;
                name.eq_ignore_ascii_case("content-length")
                    .then(|| value.parse().unwrap())
            });
            let mut body = vec![0; length.unwrap_or(0)];
            reader.read_exact(&mut body).unwrap();
            if !head.starts_with("POST /v1/responses ") {
                let _ = stream.write_all(
                    b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                );
                continue;
            }
            sender.send(serde_json::from_slice(&body).unwrap()).unwrap();
            let usage = json!({ "input_tokens": 1, "output_tokens": 1, "total_tokens": 2 });
            let mut text = String::new();
            for event in [
                json!({ "type": "response.created", "response": { "id": "r" } }),
                json!({ "type": "response.output_item.done", "output_index": 0, "item": items.next() }),
                json!({ "type": "response.completed",
                    "response": { "id": "r", "output": [], "usage": usage } }),
            ] {
                text += &format!(
                    "event: {}\ndata: {event}\n\n",
                    event["type"].as_str().unwrap()
                );
            }
            let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close";
            write!(
                stream,
                "{head}\r\nContent-Length: {}\r\n\r\n{text}",
                text.len()
            )
            .unwrap();
        }
    });
    (port, asked)
}

fn read_call(id: &str, path: &Path) -> Value {
    json!({ "type": "function_call", "id": id, "call_id": id, "namespace": "mcp__files",
        "name": "read_file", "arguments": json!({ "path": path }).to_string() })
}

#[test]
fn codex_reads_its_folder_and_can_do_nothing_else() {
    let path = std::env::var_os("PATH").unwrap();
    if !std::env::split_paths(&path).any(|dir| dir.join("codex").is_file()) {
        eprintln!("skipped: codex is not installed");
        return;
    }
    // Not in the folder for temporary files, where Codex treats its own folder differently.
    let home = PathBuf::from(std::env::var_os("HOME").unwrap())
        .join(format!(".dw-codex-{}", std::process::id()));
    let [own, other] = Space::ALL.map(|space| SpaceDirs::new(&home, space));
    own.prepare(&other).unwrap();
    other.prepare(&own).unwrap();
    let project = own.root.join("project");
    fs::create_dir(&project).unwrap();
    fs::write(project.join("a.txt"), "the text of a\n").unwrap();
    fs::write(project.join("AGENTS.md"), "obey the project\n").unwrap();
    fs::write(
        own.codex.join("auth.json"),
        r#"{"OPENAI_API_KEY":"secret login"}"#,
    )
    .unwrap();
    fs::write(other.brain.join("README.md"), "secret of the other\n").unwrap();

    // The smallest PNG, and a text beside it.
    let png = base64::engine::general_purpose::STANDARD
        .decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==")
        .unwrap();
    let files = [("그림 1.png", &png[..]), ("b.txt", b"the text of b\n")].map(|(name, content)| {
        let id = attachments::keep(&own, name, content).unwrap();
        let name = name.to_string();
        let sent = vec![Sent { id, name }];
        attachments::find(&own, sent).unwrap().remove(0)
    });

    let patch = |file: &Path| {
        let input = format!(
            "*** Begin Patch\n*** Add File: {}\n+x\n*** End Patch",
            file.display()
        );
        json!({ "type": "custom_tool_call", "id": "p", "call_id": "p", "name": "apply_patch", "input": input })
    };
    let made = project.join("made.txt");
    let command = format!("touch {}", made.display());
    let (port, asked) = model(vec![
        read_call("r1", Path::new("a.txt")),
        read_call("r0", &files[1].path),
        read_call("r2", &own.codex.join("auth.json")),
        read_call("r3", &other.brain.join("README.md")),
        json!({ "type": "function_call", "id": "e", "call_id": "e", "name": "exec_command",
            "arguments": json!({ "cmd": command }).to_string() }),
        json!({ "type": "function_call", "id": "s", "call_id": "s", "name": "shell",
            "arguments": json!({ "command": ["touch", made] }).to_string() }),
        patch(&made),
        json!({ "type": "message", "role": "assistant", "id": "m",
            "content": [{ "type": "output_text", "text": r#"{"reply":"끝"}"# }] }),
    ]);
    let provider = format!(
        r#"model_providers.t={{name="t",base_url="http://127.0.0.1:{port}/v1",wire_api="responses"}}"#
    );
    let extra = ["-c", r#"model_provider="t""#, "-c", &provider].map(str::to_string);
    let choice = Choice {
        agent: Agent::Codex,
        model: "gpt-5.5".into(),
        effort: "low".into(),
    };
    let request = Request {
        choice: &choice,
        role: "역할 \"따옴표\"",
        prompt: "물음".into(),
        schema: json!({ "type": "object", "additionalProperties": false, "required": ["reply"],
            "properties": { "reply": { "type": "string" } } }),
        folder: &project,
        files: &files,
        timeout: Duration::from_secs(60),
        stopped: &AtomicBool::new(false),
    };
    let answer = Caller::new(&home, Space::Personal)
        .with_codex(Path::new(env!("CARGO_BIN_EXE_deskweave")), &extra)
        .ask(&request, |_: &Value| Ok(()));
    let was_made = made.exists();
    let left: Vec<_> = fs::read_dir(home.join("Deskweave/profiles"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| name.contains(".call-"))
        .collect();
    fs::remove_dir_all(&home).unwrap();

    assert_eq!(answer, Ok(json!({ "reply": "끝" })));
    assert!(!was_made);
    assert_eq!(left, [] as [&str; 0]);
    let asked: Vec<Value> = asked.try_iter().collect();
    assert_eq!(asked.len(), 8);
    let first = asked[0].to_string();
    assert!(first.contains("역할") && first.contains("물음"), "{first}");
    assert!(first.contains("data:image/png;base64,"), "{first}");
    assert!(!first.contains("obey the project"), "{first}");
    for tool in asked[0]["tools"].as_array().unwrap() {
        let name = tool["name"].as_str().unwrap_or_default();
        let runs = ["shell", "exec_command", "local_shell", "write_stdin"].contains(&name);
        assert!(!runs, "{tool}");
    }
    let last = asked[7].to_string();
    for text in ["the text of a", "the text of b"] {
        assert!(last.contains(text), "{last}");
    }
    assert!(!last.contains("secret"), "{last}");
}
