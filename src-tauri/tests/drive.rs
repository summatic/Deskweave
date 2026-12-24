//! Signs in to and uses a local server that answers like Google.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;

use deskweave_lib::drive::{keep_copy, Client, DriveError, Google, Keys, SignIn, Token};
use deskweave_lib::space::{Space, SpaceDirs};
use serde_json::{json, Value};

/// The first line and the body of every request, percent-decoded.
type Seen = Arc<Mutex<Vec<(String, String)>>>;
type Answer = fn(&str, &str) -> (u16, String);

fn serve(answer: Answer) -> (Google, Seen) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let seen = Seen::default();
    let noted = seen.clone();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut lines = Vec::new();
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if line.trim().is_empty() {
                    break;
                }
                lines.push(line.trim().to_string());
            }
            let length = lines.iter().find_map(|line| {
                let (name, value) = line.split_once(": ")?;
                name.eq_ignore_ascii_case("content-length")
                    .then(|| value.parse().unwrap())
            });
            let mut body = vec![0; length.unwrap_or(0)];
            reader.read_exact(&mut body).unwrap();
            let plain = |text: &str| {
                let text = text.replace('+', " ");
                let text = percent_encoding::percent_decode_str(&text);
                text.decode_utf8().unwrap().into_owned()
            };
            let (first, body) = (plain(&lines[0]), String::from_utf8(body).unwrap());
            let (status, text) = answer(&first, &body);
            noted.lock().unwrap().push((first, body));
            write!(
                stream,
                "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
                text.len()
            )
            .unwrap();
        }
    });
    let google = Google {
        accounts: address.clone(),
        api: address,
    };
    (google, seen)
}

fn file(id: &str, name: &str, mime: &str) -> Value {
    json!({
        "id": id,
        "name": name,
        "mimeType": mime,
        "modifiedTime": "2026-12-24T01:00:00.000Z",
        "webViewLink": format!("https://drive.google.com/{id}"),
        "capabilities": { "canEdit": true },
    })
}

fn drive(first: &str, _: &str) -> (u16, String) {
    let note = file("n1", "메모.md", "text/markdown");
    let doc = file("d1", "계획", "application/vnd.google-apps.document");
    let picture = file("p1", "a.png", "image/png");
    let answer = if first.starts_with("GET /drive/v3/files?") {
        json!({ "files": [note, doc, picture], "nextPageToken": "x" }).to_string()
    } else if first.contains("/files/d1/export") {
        "# 계획".into()
    } else if first.contains("alt=media") {
        "첫 줄\n".into()
    } else if first.contains("/files/n1") {
        note.to_string()
    } else if first.contains("/files/d1") || first.starts_with("POST /upload/") {
        doc.to_string()
    } else if first.contains("/files/p1") {
        picture.to_string()
    } else {
        return (404, "{}".into());
    };
    (200, answer)
}

#[test]
fn files_are_found_and_read() {
    let (google, seen) = serve(drive);
    let client = Client::new(google, "t");
    let found = client.list("it's", None).unwrap();
    assert!(found.more);
    let editable: Vec<bool> = found.files.iter().map(|file| file.editable).collect();
    assert_eq!(editable, [true, false, false]);
    client.list("", None).unwrap();
    client.list("", Some("f1")).unwrap();

    assert_eq!(client.read("n1").unwrap().text.unwrap(), "첫 줄\n");
    assert_eq!(client.read("d1").unwrap().text.unwrap(), "# 계획");
    assert_eq!(client.read("p1").unwrap().text, None);
    assert!(client.read("../about").is_err());
    let missing = client.read("zz").unwrap_err();
    assert!(matches!(missing, DriveError::Other(text) if text.contains("권한")));

    let seen = seen.lock().unwrap();
    assert!(seen[0].0.contains(r"name contains 'it\'s'"), "{seen:?}");
    assert!(!seen[0].0.contains("orderBy"));
    assert!(seen[1].0.contains("orderBy=modifiedTime desc"));
    assert!(seen[2].0.contains("'f1' in parents"));
}

#[test]
fn text_is_saved_as_new_and_over_what_was_seen_only() {
    let (google, seen) = serve(drive);
    let client = Client::new(google, "t");
    client.create("보고.md", "# 글", true).unwrap();
    client.create("보고.html", "<p>글", false).unwrap();
    client
        .update("n1", "새 글", "2026-12-24T01:00:00.000Z")
        .unwrap();
    let before = seen.lock().unwrap().len();
    let changed = client.update("n1", "새 글", "2026-12-23T01:00:00.000Z");
    assert!(matches!(changed, Err(DriveError::Other(text)) if text.contains("바뀌어")));
    // Its layout and comments would be lost.
    let document = client.update("d1", "새 글", "2026-12-24T01:00:00.000Z");
    assert!(document.is_err());

    let seen = seen.lock().unwrap();
    let as_document = r#"{"mimeType":"application/vnd.google-apps.document","name":"보고"}"#;
    assert!(seen[0].1.contains(as_document), "{}", seen[0].1);
    assert!(seen[0]
        .1
        .contains("text/markdown; charset=UTF-8\r\n\r\n# 글\r\n--"));
    assert!(seen[1]
        .1
        .contains(r#"{"mimeType":"text/html","name":"보고.html"}"#));
    let saved = seen.iter().filter(|(first, _)| first.starts_with("PATCH"));
    let saved: Vec<&str> = saved.map(|(_, body)| body.as_str()).collect();
    assert_eq!(saved, ["새 글"]);
    assert!(seen[before..]
        .iter()
        .all(|(first, _)| first.starts_with("GET")));
}

fn accounts(first: &str, body: &str) -> (u16, String) {
    let answer = if first.contains("/about") {
        json!({ "user": { "emailAddress": "a@example.com" } })
    } else if body.contains("code=part") {
        json!({ "access_token": "t", "refresh_token": "r", "expires_in": 3600, "scope": "openid" })
    } else if body.contains("refresh_token=old") {
        return (400, json!({ "error": "invalid_grant" }).to_string());
    } else {
        let scope = "openid https://www.googleapis.com/auth/drive";
        json!({ "access_token": "t", "refresh_token": "r", "expires_in": 3600, "scope": scope })
    };
    (200, answer.to_string())
}

fn keys(refresh: &str) -> Keys {
    Keys {
        client: "c".into(),
        secret: "s".into(),
        refresh: refresh.into(),
        account: String::new(),
    }
}

/// Comes back from the browser. `query` gets the state that Google was given.
fn come_back(sign_in: &SignIn, query: impl Fn(&str) -> String) -> String {
    let address = tauri::Url::parse(&sign_in.address).unwrap();
    let given = |name: &str| {
        let mut pairs = address.query_pairs();
        pairs.find(|(key, _)| key == name).unwrap().1.into_owned()
    };
    let redirect = given("redirect_uri");
    let mut stream = TcpStream::connect(redirect.trim_start_matches("http://")).unwrap();
    write!(
        stream,
        "GET /?{} HTTP/1.1\r\nHost: x\r\n\r\n",
        query(&given("state"))
    )
    .unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    answer
}

#[test]
fn only_an_answer_to_this_sign_in_is_taken() {
    let (google, seen) = serve(accounts);
    let sign_in = SignIn::new("c").unwrap();
    let code = thread::scope(|scope| {
        let code = scope.spawn(|| sign_in.code(|| true));
        assert!(come_back(&sign_in, |_| "code=evil&state=x".into()).contains("404"));
        assert!(come_back(&sign_in, |state| format!("code=good&state={state}")).contains("200"));
        code.join().unwrap().unwrap()
    });
    assert_eq!(code, "good");
    let (known, token) = sign_in.finish(&google, keys(""), &code).unwrap();
    assert_eq!([known.refresh, known.account], ["r", "a@example.com"]);
    assert_eq!(token.value, "t");
    assert!(seen.lock().unwrap()[0].1.contains("code_verifier="));

    let refused = sign_in.finish(&google, keys(""), "part");
    assert!(refused.err().unwrap().contains("체크"));
    let sign_in = SignIn::new("c").unwrap();
    assert!(sign_in.code(|| false).is_err());
}

#[test]
fn an_ended_login_is_told_apart_from_other_failures() {
    let (google, _) = serve(accounts);
    assert!(Token::renewed(&google, &keys("r")).is_ok());
    let ended = Token::renewed(&google, &keys("old"));
    assert_eq!(ended.err(), Some(DriveError::Expired));
    let gone = Google {
        accounts: "http://127.0.0.1:1".into(),
        ..google
    };
    let offline = Token::renewed(&gone, &keys("r"));
    assert!(matches!(offline.err(), Some(DriveError::Other(_))));
}

#[test]
fn a_copy_stays_in_the_window_and_replaces_nothing() {
    let home = std::env::temp_dir().join(format!("dw-drive-{}", std::process::id()));
    let [dirs, other] = Space::ALL.map(|space| SpaceDirs::new(&home, space));
    dirs.prepare(&other).unwrap();
    other.prepare(&dirs).unwrap();
    let (google, _) = serve(drive);
    let note = Client::new(google, "t").read("n1").unwrap().file;
    assert_eq!(keep_copy(&dirs, &note, "하나").unwrap(), "Drive 메모.md");
    assert_eq!(keep_copy(&dirs, &note, "둘").unwrap(), "Drive 메모 (2).md");
    let first = std::fs::read_to_string(dirs.artifacts.join("Drive 메모.md"));
    assert_eq!(first.unwrap(), "하나");

    std::fs::remove_dir_all(&dirs.artifacts).unwrap();
    std::os::unix::fs::symlink(&other.artifacts, &dirs.artifacts).unwrap();
    assert!(keep_copy(&dirs, &note, "셋").is_err());
    std::fs::remove_dir_all(&home).unwrap();
}
