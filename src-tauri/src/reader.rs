//! Lets an agent without a shell read one folder. Codex has no tool of its own that only reads, so
//! the app starts itself as an MCP server that offers three, and Codex's commands are switched off.

use std::collections::VecDeque;
use std::ffi::OsString;
use std::fs;
use std::io::{self, BufRead, Read, Write};
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

/// The first argument that makes the app a server instead of opening its windows.
pub const FLAG: &str = "--read-files";
/// Comes after the closed folders, and before other folders that can be read.
pub const ALSO: &str = "--also";
const MOST_LINES: usize = 2_000;
const MOST_CHARS: usize = 60_000;
const MOST_FILES: usize = 1_000;
const MOST_MATCHES: usize = 200;
const MOST_CHARS_PER_MATCH: usize = 300;
const MOST_BYTES: u64 = 2_000_000;
/// Full of files that nobody wrote by hand.
const SKIPPED: &[&str] = &[".git", "node_modules", "target"];

/// Serves and returns true if the program was started for that. Has to come first in `main`.
pub fn serve_if_asked() -> bool {
    let mut args = std::env::args_os().skip(1);
    if args.next().is_none_or(|first| first != FLAG) {
        return false;
    }
    let Some(root) = args.next() else {
        eprintln!("{FLAG} needs a folder");
        std::process::exit(2);
    };
    match Files::new(Path::new(&root), args) {
        Ok(files) => files.serve(io::stdin().lock(), io::stdout().lock()),
        Err(err) => {
            eprintln!("{}: {err}", Path::new(&root).display());
            std::process::exit(2);
        }
    }
    true
}

struct Files {
    root: PathBuf,
    closed: Vec<PathBuf>,
    also: Vec<PathBuf>,
}

impl Files {
    /// `others` are folders inside `root` that stay unread, such as the one with the logins, and after
    /// `ALSO` those outside it that can be read.
    fn new(root: &Path, others: impl Iterator<Item = OsString>) -> io::Result<Self> {
        let others: Vec<_> = others.collect();
        let mut parts = others.splitn(2, |other| other == ALSO);
        // One that is not there has nothing to read.
        let mut next = || {
            let folders = parts.next().unwrap_or_default().iter();
            let real = folders.filter_map(|path| Path::new(path).canonicalize().ok());
            real.collect()
        };
        Ok(Self {
            root: root.canonicalize()?,
            closed: next(),
            also: next(),
        })
    }

    fn serve(&self, input: impl BufRead, mut output: impl Write) {
        for line in input.lines().map_while(Result::ok) {
            let Ok(message) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            // A notification wants no answer.
            if message["id"].is_null() {
                continue;
            }
            let mut answer = self.answer(&message);
            answer["jsonrpc"] = json!("2.0");
            answer["id"] = message["id"].clone();
            if writeln!(output, "{answer}")
                .and_then(|()| output.flush())
                .is_err()
            {
                return;
            }
        }
    }

    fn answer(&self, message: &Value) -> Value {
        let params = &message["params"];
        match message["method"].as_str().unwrap_or_default() {
            "initialize" => json!({ "result": {
                "protocolVersion": params["protocolVersion"],
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "deskweave-files", "version": env!("CARGO_PKG_VERSION") },
            } }),
            "ping" => json!({ "result": {} }),
            "tools/list" => json!({ "result": { "tools": tools() } }),
            "tools/call" => {
                let done = self.call(
                    params["name"].as_str().unwrap_or_default(),
                    &params["arguments"],
                );
                let failed = done.is_err();
                let text = done.unwrap_or_else(|problem| problem);
                json!({ "result": {
                    "content": [{ "type": "text", "text": text }],
                    "isError": failed,
                } })
            }
            _ => json!({ "error": { "code": -32601, "message": "unknown method" } }),
        }
    }

    fn call(&self, tool: &str, arguments: &Value) -> Result<String, String> {
        let path = self.open(arguments["path"].as_str().unwrap_or("."))?;
        match tool {
            "read_file" => {
                let first = arguments["first_line"].as_u64().unwrap_or(1).max(1);
                read(&path, first as usize)
            }
            "list_files" => {
                let (files, more) = self.files(&path, MOST_FILES);
                let mut lines: Vec<String> = files.iter().map(|file| self.shown(file)).collect();
                if more {
                    lines.push(format!("[{MOST_FILES}개까지만 보입니다. path로 좁히세요]"));
                }
                Ok(lines.join("\n"))
            }
            "search_files" => {
                let text = arguments["text"].as_str().unwrap_or_default();
                if text.is_empty() {
                    return Err("text가 비어 있습니다.".into());
                }
                Ok(self.search(&path, text))
            }
            _ => Err("없는 도구입니다.".into()),
        }
    }

    /// The real path, if it is one that may be read.
    fn open(&self, path: &str) -> Result<PathBuf, String> {
        let real = self
            .root
            .join(path)
            .canonicalize()
            .map_err(|err| format!("{path}: {err}"))?;
        if self.may_read(&real) {
            Ok(real)
        } else {
            Err(format!("{path}: 읽을 수 없는 폴더입니다."))
        }
    }

    fn may_read(&self, real: &Path) -> bool {
        let mut open = std::iter::once(&self.root).chain(&self.also);
        open.any(|folder| real.starts_with(folder))
            && !self.closed.iter().any(|closed| real.starts_with(closed))
    }

    fn shown(&self, file: &Path) -> String {
        let path = file.strip_prefix(&self.root).unwrap_or(file);
        path.display().to_string()
    }

    /// The files under `start`, the nearest first, and whether there are more. Links are left out,
    /// because they can lead anywhere.
    fn files(&self, start: &Path, most: usize) -> (Vec<PathBuf>, bool) {
        if start.is_file() {
            return (vec![start.to_path_buf()], false);
        }
        let mut found = Vec::new();
        let mut folders = VecDeque::from([start.to_path_buf()]);
        while let Some(folder) = folders.pop_front() {
            let entries = fs::read_dir(folder).into_iter().flatten().flatten();
            let mut entries: Vec<_> = entries.collect();
            entries.sort_by_key(fs::DirEntry::file_name);
            for entry in entries {
                let path = entry.path();
                let Ok(kind) = entry.file_type() else {
                    continue;
                };
                if kind.is_dir() {
                    let skipped = SKIPPED.iter().any(|name| entry.file_name() == *name);
                    if !skipped && self.may_read(&path) {
                        folders.push_back(path);
                    }
                } else if kind.is_file() {
                    if found.len() == most {
                        return (found, true);
                    }
                    found.push(path);
                }
            }
        }
        (found, false)
    }

    fn search(&self, start: &Path, text: &str) -> String {
        let wanted = text.to_lowercase();
        let mut found = Vec::new();
        for file in self.files(start, usize::MAX).0 {
            // What is not text has nothing to show.
            let Ok(content) = text_of(&file) else {
                continue;
            };
            for (index, line) in content.lines().enumerate() {
                if !line.to_lowercase().contains(&wanted) {
                    continue;
                }
                if found.len() == MOST_MATCHES {
                    found.push(format!(
                        "[{MOST_MATCHES}개까지만 보입니다. path로 좁히세요]"
                    ));
                    return found.join("\n");
                }
                let line: String = line.trim().chars().take(MOST_CHARS_PER_MATCH).collect();
                found.push(format!("{}:{}: {line}", self.shown(&file), index + 1));
            }
        }
        if found.is_empty() {
            return "찾지 못했습니다.".into();
        }
        found.join("\n")
    }
}

fn text_of(file: &Path) -> Result<String, String> {
    let mut content = Vec::new();
    let kind = fs::metadata(file).map_err(|err| err.to_string())?;
    // Opening a pipe would wait forever.
    if !kind.is_file() {
        return Err("파일이 아닙니다.".into());
    }
    if kind.len() > MOST_BYTES {
        return Err("너무 큰 파일입니다.".into());
    }
    fs::File::open(file)
        .and_then(|file| file.take(MOST_BYTES).read_to_end(&mut content))
        .map_err(|err| err.to_string())?;
    String::from_utf8(content).map_err(|_| "글이 아닌 파일입니다.".into())
}

fn read(file: &Path, first: usize) -> Result<String, String> {
    let content = text_of(file)?;
    let total = content.lines().count();
    let mut shown = String::new();
    let mut next = first;
    let mut length = 0;
    for line in content.lines().skip(first - 1).take(MOST_LINES) {
        let line: String = line.chars().take(MOST_CHARS).collect();
        length += line.chars().count() + 1;
        if length > MOST_CHARS && next > first {
            break;
        }
        shown += &line;
        shown.push('\n');
        next += 1;
    }
    if next <= total {
        shown += &format!("[전체 {total}줄. first_line {next}부터 이어 읽을 수 있습니다]\n");
    }
    Ok(shown)
}

fn tools() -> Value {
    let path = json!({
        "type": "string",
        "description": "Relative to the folder you work in, or a full path.",
    });
    let tool = |name: &str, description: &str, properties: Value, required: &[&str]| {
        json!({
            "name": name,
            "description": description,
            "inputSchema": {
                "type": "object",
                "properties": properties,
                "required": required,
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": true, "openWorldHint": false },
        })
    };
    json!([
        tool(
            "read_file",
            "Reads a text file.",
            json!({ "path": path, "first_line": { "type": "integer", "minimum": 1 } }),
            &["path"],
        ),
        tool(
            "list_files",
            "Lists all files in a folder and the folders inside it.",
            json!({ "path": path }),
            &[],
        ),
        tool(
            "search_files",
            "Finds the lines that contain a text, in all files of a folder. Upper and lower case count as the same.",
            json!({ "text": { "type": "string" }, "path": path }),
            &["text"],
        ),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let base = std::env::temp_dir().join(format!("dw-reader-{name}-{}", std::process::id()));
        for dir in ["root/sub", "root/accounts", "root/node_modules", "outside"] {
            fs::create_dir_all(base.join(dir)).unwrap();
        }
        for (file, text) in [
            ("root/a.txt", "하나\nTwo\n셋\n"),
            ("root/sub/b.txt", "two\n"),
            ("root/accounts/login", "secret two\n"),
            ("root/node_modules/c.txt", "two\n"),
            ("outside/d.txt", "secret two\n"),
        ] {
            fs::write(base.join(file), text).unwrap();
        }
        base
    }

    fn files(base: &Path) -> Files {
        let root = base.join("root");
        Files::new(&root, [root.join("accounts").into()].into_iter()).unwrap()
    }

    #[test]
    fn only_the_open_part_of_the_folder_can_be_read() {
        let base = folder("closed");
        std::os::unix::fs::symlink(base.join("outside"), base.join("root/link")).unwrap();
        let files = files(&base);
        let read = |path: &str| files.call("read_file", &json!({ "path": path }));
        assert_eq!(read("a.txt").unwrap(), "하나\nTwo\n셋\n");
        let outside = base.join("outside/d.txt");
        for path in [
            "../outside/d.txt",
            "link/d.txt",
            "accounts/login",
            "sub/../accounts/login",
            outside.to_str().unwrap(),
            "sub",
        ] {
            assert!(read(path).is_err(), "{path}");
        }
        assert_eq!(
            files.call("list_files", &json!({})).unwrap(),
            "a.txt\nsub/b.txt"
        );
        assert_eq!(
            files
                .call("search_files", &json!({ "text": "TWO" }))
                .unwrap(),
            "a.txt:2: Two\nsub/b.txt:1: two"
        );
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn another_folder_can_be_opened_by_its_full_path() {
        let base = folder("also");
        let root = base.join("root");
        let others = [root.join("accounts"), ALSO.into(), base.join("outside")];
        let files = Files::new(&root, others.into_iter().map(Into::into)).unwrap();
        let outside = base.join("outside").canonicalize().unwrap();
        let note = outside.join("d.txt");
        let call = |tool: &str, path: &Path| files.call(tool, &json!({ "path": path }));
        assert_eq!(call("read_file", &note).unwrap(), "secret two\n");
        let listed = call("list_files", &outside).unwrap();
        assert_eq!(listed, note.display().to_string());
        assert!(call("read_file", &root.join("accounts/login")).is_err());
        assert!(call("list_files", &base).is_err());
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn a_long_file_is_read_in_parts() {
        let base = folder("long");
        let long: String = (1..=MOST_LINES + 1)
            .map(|line| format!("{line}\n"))
            .collect();
        fs::write(base.join("root/long.txt"), long).unwrap();
        let files = files(&base);
        let part = |first: usize| {
            let arguments = json!({ "path": "long.txt", "first_line": first });
            files.call("read_file", &arguments).unwrap()
        };
        assert!(
            part(1).ends_with("2000\n[전체 2001줄. first_line 2001부터 이어 읽을 수 있습니다]\n")
        );
        assert_eq!(part(2001), "2001\n");
        assert_eq!(part(9999), "");
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn it_speaks_the_protocol() {
        let base = folder("protocol");
        let input = concat!(
            r#"{"id":0,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}"#,
            "\n",
            r#"{"method":"notifications/initialized"}"#,
            "\n",
            r#"{"id":1,"method":"other"}"#,
            "\n",
            r#"{"id":2,"method":"tools/call","params":{"name":"write_file","arguments":{}}}"#,
            "\n",
        );
        let mut output = Vec::new();
        files(&base).serve(input.as_bytes(), &mut output);
        let output = String::from_utf8(output).unwrap();
        let answers: Vec<Value> = output
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(answers.len(), 3);
        assert_eq!(answers[0]["result"]["protocolVersion"], "2025-06-18");
        assert_eq!(answers[1]["error"]["code"], -32601);
        assert_eq!(answers[2]["result"]["isError"], true);
        fs::remove_dir_all(&base).unwrap();
    }
}
