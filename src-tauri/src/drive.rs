//! Finds, reads and saves files in the Google Drive of the window's own account.
//!
//! There is no Google client that comes with the app, so the user makes one, as with Slack. The page
//! sends its keys in once and never gets them or a token back. Deleting and sharing are left to
//! Google's own pages: nothing here can do either.

use std::collections::HashMap;
use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tauri::{Manager, Url, WebviewWindow};
use ureq::http::Response;
use ureq::tls::{RootCerts, TlsConfig};
use ureq::{Agent, Body};

use crate::language;
use crate::links::open_link;
use crate::secrets;
use crate::space::{Space, SpaceDirs};

const SECRET: &str = "google-drive";
const SIGN_IN: &str = "https://accounts.google.com/o/oauth2/v2/auth";
/// Reading and changing files that the app has not made itself takes the whole of Drive.
const SCOPE: &str = "https://www.googleapis.com/auth/drive";
const SIGN_IN_TIME: Duration = Duration::from_secs(5 * 60);
const FIELDS: &str = "id,name,mimeType,modifiedTime,webViewLink,capabilities(canEdit)";
const MAX_BYTES: u64 = 10 * 1024 * 1024;

const FOLDER: &str = "application/vnd.google-apps.folder";
const DOCUMENT: &str = "application/vnd.google-apps.document";
const MARKDOWN: &str = "text/markdown";

/// Google's addresses. A field each, so that tests can use a local server.
#[derive(Clone)]
pub struct Google {
    pub accounts: String,
    pub api: String,
}

impl Default for Google {
    fn default() -> Self {
        Self {
            accounts: "https://oauth2.googleapis.com".into(),
            api: "https://www.googleapis.com".into(),
        }
    }
}

/// What the keychain holds.
#[derive(Clone, Deserialize, Serialize)]
pub struct Keys {
    pub client: String,
    pub secret: String,
    /// Empty until the user has signed in, and again once Google no longer takes it.
    pub refresh: String,
    pub account: String,
}

#[derive(Debug, PartialEq)]
pub enum DriveError {
    /// The user has to sign in again.
    Expired,
    Other(String),
}

impl From<DriveError> for String {
    fn from(err: DriveError) -> Self {
        match err {
            DriveError::Expired => {
                "Google 로그인이 끝났습니다. Drive 창에서 다시 로그인해 주세요.".into()
            }
            DriveError::Other(message) => message,
        }
    }
}

fn other(message: impl Into<String>) -> DriveError {
    DriveError::Other(message.into())
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct File {
    pub id: String,
    pub name: String,
    pub mime: String,
    pub modified: String,
    pub link: String,
    pub folder: bool,
    /// Whether its text can be changed here. Google's own documents cannot: writing their text back
    /// would lose their layout and comments.
    pub editable: bool,
}

impl File {
    fn from(value: &Value) -> Self {
        let text = |key: &str| value[key].as_str().unwrap_or_default().to_string();
        let mut file = Self {
            id: text("id"),
            name: text("name"),
            mime: text("mimeType"),
            modified: text("modifiedTime"),
            link: text("webViewLink"),
            folder: false,
            editable: false,
        };
        file.folder = file.mime == FOLDER;
        file.editable = file.is_text() && value["capabilities"]["canEdit"] == true;
        file
    }

    fn is_text(&self) -> bool {
        let ending = self.name.rsplit_once('.').map_or("", |(_, ending)| ending);
        let known = ["md", "markdown", "txt", "csv", "json", "yaml", "yml"];
        self.mime.starts_with("text/")
            || self.mime == "application/json"
            || known.contains(&ending.to_ascii_lowercase().as_str())
    }

    /// The form in which Google gives out one of its own documents as text.
    fn exported_as(&self) -> Option<&'static str> {
        match self.mime.as_str() {
            DOCUMENT => Some(MARKDOWN),
            "application/vnd.google-apps.spreadsheet" => Some("text/csv"),
            "application/vnd.google-apps.presentation" => Some("text/plain"),
            _ => None,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Files {
    pub files: Vec<File>,
    /// Google has more than were asked for.
    pub more: bool,
}

#[derive(Debug, Serialize)]
pub struct Opened {
    pub file: File,
    /// `None` for a file that is not text.
    pub text: Option<String>,
}

pub struct Client {
    agent: Agent,
    google: Google,
    authorization: String,
}

fn agent() -> Agent {
    // The system's certificates, because company networks often add their own.
    let tls = TlsConfig::builder()
        .root_certs(RootCerts::PlatformVerifier)
        .build();
    Agent::config_builder()
        .tls_config(tls)
        .proxy(crate::network::proxy())
        .timeout_global(Some(Duration::from_secs(60)))
        .http_status_as_error(false)
        .user_agent("deskweave")
        .build()
        .into()
}

fn sent(answer: Result<Response<Body>, ureq::Error>) -> Result<Response<Body>, DriveError> {
    let mut answer = answer.map_err(|err| other(format!("Google에 연결하지 못했습니다: {err}")))?;
    let status = answer.status().as_u16();
    if (200..300).contains(&status) {
        return Ok(answer);
    }
    if status == 401 {
        return Err(DriveError::Expired);
    }
    let body: Value = answer.body_mut().read_json().unwrap_or_default();
    let reason = body["error"]["errors"][0]["reason"]
        .as_str()
        .unwrap_or_default();
    Err(other(match (status, reason) {
        (_, "accessNotConfigured") => {
            "Google Cloud 프로젝트에서 Google Drive API가 꺼져 있습니다. 켠 뒤 다시 시도해 주세요."
                .into()
        }
        (429, _) | (_, "rateLimitExceeded" | "userRateLimitExceeded") => {
            "Google 요청 한도에 닿았습니다. 잠시 뒤 다시 시도해 주세요.".into()
        }
        (_, "exportSizeLimitExceeded") => {
            "문서가 10MB를 넘어 여기서는 읽을 수 없습니다. 브라우저에서 열어 주세요.".into()
        }
        (403, _) => "이 파일에 필요한 권한이 없습니다.".into(),
        (404, _) => "파일이 없거나 볼 권한이 없습니다.".into(),
        _ => format!("Google이 오류 {status}을(를) 보냈습니다."),
    }))
}

fn unread(err: impl std::fmt::Display) -> DriveError {
    other(format!("Google 응답을 읽지 못했습니다: {err}"))
}

/// IDs come from the page and go into an address.
fn checked(id: &str) -> Result<&str, DriveError> {
    let plain = |byte: u8| byte.is_ascii_alphanumeric() || b"-_".contains(&byte);
    if id.is_empty() || !id.bytes().all(plain) {
        return Err(other("알 수 없는 파일입니다."));
    }
    Ok(id)
}

impl Client {
    pub fn new(google: Google, token: &str) -> Self {
        Self {
            agent: agent(),
            google,
            authorization: format!("Bearer {token}"),
        }
    }

    fn get(&self, path: &str, query: &[(&str, &str)]) -> Result<Response<Body>, DriveError> {
        sent(
            self.agent
                .get(format!("{}/drive/v3/{path}", self.google.api))
                .query_pairs(query.iter().copied())
                .header("Authorization", &self.authorization)
                .call(),
        )
    }

    fn json(&self, path: &str, query: &[(&str, &str)]) -> Result<Value, DriveError> {
        self.get(path, query)?
            .body_mut()
            .read_json()
            .map_err(unread)
    }

    pub fn account(&self) -> Result<String, DriveError> {
        let about = self.json("about", &[("fields", "user(emailAddress)")])?;
        let account = about["user"]["emailAddress"].as_str();
        Ok(account.unwrap_or_default().to_string())
    }

    /// What is in `folder`, what holds `words`, or without either the files changed last.
    pub fn list(&self, words: &str, folder: Option<&str>) -> Result<Files, DriveError> {
        let words = words.trim().replace('\\', "\\\\").replace('\'', "\\'");
        let mut query = "trashed = false".to_string();
        if !words.is_empty() {
            query += &format!(" and (name contains '{words}' or fullText contains '{words}')");
        } else if let Some(folder) = folder {
            query += &format!(" and '{}' in parents", checked(folder)?);
        } else {
            query += &format!(" and mimeType != '{FOLDER}'");
        }
        let fields = format!("nextPageToken,files({FIELDS})");
        let mut asked = vec![
            ("q", query.as_str()),
            ("fields", &fields),
            ("pageSize", "50"),
            ("supportsAllDrives", "true"),
            ("includeItemsFromAllDrives", "true"),
        ];
        // Google puts the best match first and refuses another order for a search in the text.
        if words.is_empty() {
            let by_name = folder.is_some();
            asked.push((
                "orderBy",
                if by_name {
                    "folder,name_natural"
                } else {
                    "modifiedTime desc"
                },
            ));
        }
        let found = self.json("files", &asked)?;
        Ok(Files {
            files: found["files"]
                .as_array()
                .map_or(vec![], |files| files.iter().map(File::from).collect()),
            more: found["nextPageToken"].is_string(),
        })
    }

    fn file(&self, id: &str) -> Result<File, DriveError> {
        let path = format!("files/{}", checked(id)?);
        let query = [("fields", FIELDS), ("supportsAllDrives", "true")];
        Ok(File::from(&self.json(&path, &query)?))
    }

    pub fn read(&self, id: &str) -> Result<Opened, DriveError> {
        let file = self.file(id)?;
        let mut answer = if let Some(form) = file.exported_as() {
            self.get(&format!("files/{id}/export"), &[("mimeType", form)])?
        } else if file.is_text() {
            let query = [("alt", "media"), ("supportsAllDrives", "true")];
            self.get(&format!("files/{id}"), &query)?
        } else {
            return Ok(Opened { file, text: None });
        };
        let mut bytes = Vec::new();
        answer
            .body_mut()
            .as_reader()
            .take(MAX_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(unread)?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(other(
                "파일이 10MB를 넘어 여기서는 읽을 수 없습니다. 브라우저에서 열어 주세요.",
            ));
        }
        // Not guessed at: saving a wrong guess would damage the file.
        let text = String::from_utf8(bytes).ok();
        Ok(Opened { file, text })
    }

    /// With `document`, Google turns the text into a document of its own.
    pub fn create(&self, name: &str, text: &str, document: bool) -> Result<File, DriveError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(other("파일 이름을 적어 주세요."));
        }
        let html = [".html", ".htm"].iter().any(|end| name.ends_with(end));
        let form = if html { "text/html" } else { MARKDOWN };
        let mut about = json!({ "name": name, "mimeType": form });
        if document {
            about["name"] = json!(name.rsplit_once('.').map_or(name, |(name, _)| name));
            about["mimeType"] = json!(DOCUMENT);
        }
        // Cannot be in the text, because nobody knows it before.
        let line = random().map_err(other)?;
        let body = format!(
            "--{line}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{about}\r\n\
             --{line}\r\nContent-Type: {form}; charset=UTF-8\r\n\r\n{text}\r\n--{line}--"
        );
        let answer = self
            .agent
            .post(format!("{}/upload/drive/v3/files", self.google.api))
            .query_pairs([("uploadType", "multipart"), ("fields", FIELDS)])
            .header("Authorization", &self.authorization)
            .header(
                "Content-Type",
                format!("multipart/related; boundary={line}"),
            )
            .send(&body);
        let made: Value = sent(answer)?.body_mut().read_json().map_err(unread)?;
        Ok(File::from(&made))
    }

    /// `seen` is the time of the last change that the user has seen.
    pub fn update(&self, id: &str, text: &str, seen: &str) -> Result<File, DriveError> {
        let file = self.file(id)?;
        if !file.editable {
            return Err(other("여기서는 고칠 수 없는 파일입니다."));
        }
        if file.modified != seen {
            return Err(other(
                "그사이 Drive에서 파일이 바뀌어 저장하지 않았습니다. 고친 글을 복사해 두고 다시 열어 주세요.",
            ));
        }
        let query = [
            ("uploadType", "media"),
            ("fields", FIELDS),
            ("supportsAllDrives", "true"),
        ];
        let answer = self
            .agent
            .patch(format!("{}/upload/drive/v3/files/{id}", self.google.api))
            .query_pairs(query)
            .header("Authorization", &self.authorization)
            .header("Content-Type", &file.mime)
            .send(text);
        let saved: Value = sent(answer)?.body_mut().read_json().map_err(unread)?;
        Ok(File::from(&saved))
    }
}

pub(crate) fn random() -> Result<String, String> {
    let mut bytes = [0; 32];
    fs::File::open("/dev/urandom")
        .and_then(|mut source| source.read_exact(&mut bytes))
        .map_err(|err| format!("임의의 값을 만들지 못했습니다: {err}"))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

/// One attempt to sign in with the browser.
pub struct SignIn {
    listener: TcpListener,
    redirect: String,
    state: String,
    verifier: String,
    pub address: String,
}

impl SignIn {
    pub fn new(client: &str) -> Result<Self, String> {
        let failed = |err: io::Error| format!("로그인을 받을 준비를 하지 못했습니다: {err}");
        let listener = TcpListener::bind("127.0.0.1:0").map_err(failed)?;
        listener.set_nonblocking(true).map_err(failed)?;
        let port = listener.local_addr().map_err(failed)?.port();
        let redirect = format!("http://127.0.0.1:{port}");
        let (state, verifier) = (random()?, random()?);
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(&verifier));
        let query = [
            ("client_id", client),
            ("redirect_uri", &redirect),
            ("response_type", "code"),
            ("scope", SCOPE),
            ("state", &state),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
            // Without these Google gives no lasting token when the user has agreed before.
            ("access_type", "offline"),
            ("prompt", "consent"),
        ];
        let address = Url::parse_with_params(SIGN_IN, query).map_err(|err| err.to_string())?;
        Ok(Self {
            listener,
            redirect,
            state,
            verifier,
            address: address.into(),
        })
    }

    /// Waits for the browser to come back. `goes_on` is asked whether to keep waiting.
    pub fn code(&self, goes_on: impl Fn() -> bool) -> Result<String, String> {
        let until = Instant::now() + SIGN_IN_TIME;
        while goes_on() {
            if Instant::now() > until {
                return Err("5분 안에 로그인이 끝나지 않아 그만두었습니다.".into());
            }
            match self.listener.accept() {
                Ok((stream, _)) => {
                    // Anything on the Mac can knock here, and only Google knows the state.
                    if let Some(answer) = self.answer(stream) {
                        return answer;
                    }
                }
                Err(_) => thread::sleep(Duration::from_millis(200)),
            }
        }
        Err("로그인을 그만두었습니다.".into())
    }

    fn answer(&self, mut stream: TcpStream) -> Option<Result<String, String>> {
        stream.set_nonblocking(false).ok()?;
        stream.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
        let mut line = String::new();
        BufReader::new((&stream).take(8192))
            .read_line(&mut line)
            .ok()?;
        let path = line.split(' ').nth(1)?;
        let url = Url::parse(&format!("{}{path}", self.redirect)).ok()?;
        let given: HashMap<_, _> = url.query_pairs().collect();
        let ours = given.get("state").is_some_and(|state| *state == self.state);
        let (status, words) = match (ours, given.contains_key("code")) {
            (false, _) => ("404 Not Found", ""),
            (_, true) => ("200 OK", "로그인했습니다. Deskweave로 돌아가세요."),
            (_, false) => ("200 OK", "연결하지 않았습니다. 이 창을 닫아도 됩니다."),
        };
        let page = format!(
            "<!doctype html><meta charset=utf-8><title>Deskweave</title><p>{}",
            language::say(words, &[])
        );
        let _ = write!(
            stream,
            "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\n\
             Content-Length: {}\r\nConnection: close\r\n\r\n{page}",
            page.len()
        );
        if !ours {
            return None;
        }
        Some(match given.get("code") {
            Some(code) => Ok(code.to_string()),
            None => Err("Google에서 허락하지 않아 연결하지 않았습니다.".into()),
        })
    }

    /// Gives the keys that can be used from now on, and the first token.
    pub fn finish(&self, google: &Google, keys: Keys, code: &str) -> Result<(Keys, Token), String> {
        let answer = ask_token(
            google,
            &[
                ("client_id", &keys.client),
                ("client_secret", &keys.secret),
                ("code", code),
                ("code_verifier", &self.verifier),
                ("grant_type", "authorization_code"),
                ("redirect_uri", &self.redirect),
            ],
        )?;
        // The user can agree to a part only.
        let scopes = answer["scope"].as_str().unwrap_or_default();
        if !scopes.split(' ').any(|scope| scope == SCOPE) {
            return Err(
                "Google Drive 권한이 빠졌습니다. 다시 연결하면서 Drive 항목을 체크해 주세요."
                    .into(),
            );
        }
        let refresh = answer["refresh_token"].as_str().unwrap_or_default();
        if refresh.is_empty() {
            return Err(
                "Google이 로그인을 이어 갈 값을 주지 않았습니다. 다시 연결해 주세요.".into(),
            );
        }
        let token = Token::from(&answer)?;
        let account = Client::new(google.clone(), &token.value).account()?;
        let refresh = refresh.to_string();
        Ok((
            Keys {
                refresh,
                account,
                ..keys
            },
            token,
        ))
    }
}

/// Lets the app in for about an hour.
#[derive(Clone)]
pub struct Token {
    pub value: String,
    /// By the clock on the wall, because the other one stands still while the Mac sleeps.
    until: SystemTime,
}

impl Token {
    fn from(answer: &Value) -> Result<Self, DriveError> {
        let value = answer["access_token"].as_str().unwrap_or_default();
        if value.is_empty() {
            return Err(other("Google이 토큰을 주지 않았습니다."));
        }
        let seconds = answer["expires_in"].as_u64().unwrap_or(0);
        Ok(Self {
            value: value.into(),
            until: SystemTime::now() + Duration::from_secs(seconds.saturating_sub(60)),
        })
    }

    pub fn renewed(google: &Google, keys: &Keys) -> Result<Self, DriveError> {
        if keys.refresh.is_empty() {
            return Err(DriveError::Expired);
        }
        Self::from(&ask_token(
            google,
            &[
                ("client_id", &keys.client),
                ("client_secret", &keys.secret),
                ("refresh_token", &keys.refresh),
                ("grant_type", "refresh_token"),
            ],
        )?)
    }
}

fn ask_token(google: &Google, form: &[(&str, &str)]) -> Result<Value, DriveError> {
    let mut answer = agent()
        .post(format!("{}/token", google.accounts))
        .send_form(form.iter().copied())
        .map_err(|err| other(format!("Google에 연결하지 못했습니다: {err}")))?;
    let body: Value = answer.body_mut().read_json().unwrap_or_default();
    if answer.status().is_success() {
        return Ok(body);
    }
    Err(match body["error"].as_str().unwrap_or_default() {
        "invalid_grant" => DriveError::Expired,
        "invalid_client" | "unauthorized_client" => other(
            "Google이 클라이언트 ID나 보안 비밀번호를 받아들이지 않습니다. 복사한 값을 확인해 주세요.",
        ),
        error => other(format!("Google 로그인에 실패했습니다: {error}")),
    })
}

#[derive(Default)]
pub struct Drives {
    tokens: Mutex<HashMap<Space, Token>>,
    /// Counts up with each attempt to sign in, so that a new one or a cancel ends the one before.
    attempts: Mutex<HashMap<Space, u64>>,
}

impl Drives {
    fn next_attempt(&self, space: Space) -> u64 {
        let mut attempts = self.attempts.lock().unwrap();
        let attempt = attempts.entry(space).or_default();
        *attempt += 1;
        *attempt
    }

    fn is_current(&self, space: Space, attempt: u64) -> bool {
        self.attempts.lock().unwrap().get(&space) == Some(&attempt)
    }

    fn token(&self, space: Space) -> Result<Token, String> {
        let known = self.tokens.lock().unwrap().get(&space).cloned();
        if let Some(token) = known.filter(|token| token.until > SystemTime::now()) {
            return Ok(token);
        }
        let mut keys = keys(space)?.ok_or(DriveError::Expired)?;
        let token = Token::renewed(&Google::default(), &keys);
        if token.as_ref().err() == Some(&DriveError::Expired) {
            // The pane then asks for a new login.
            keys.refresh.clear();
            store(space, &keys)?;
        }
        let token = token?;
        self.tokens.lock().unwrap().insert(space, token.clone());
        Ok(token)
    }

    fn with<T>(
        &self,
        space: Space,
        action: impl Fn(&Client) -> Result<T, DriveError>,
    ) -> Result<T, String> {
        let run = |token: Token| action(&Client::new(Google::default(), &token.value));
        match run(self.token(space)?) {
            // The token can end early. Google has done nothing then, so once more is safe.
            Err(DriveError::Expired) => {
                self.tokens.lock().unwrap().remove(&space);
                Ok(run(self.token(space)?)?)
            }
            done => Ok(done?),
        }
    }
}

fn keys(space: Space) -> Result<Option<Keys>, String> {
    let Some(text) = secrets::get(space, SECRET)? else {
        return Ok(None);
    };
    serde_json::from_str(&text)
        .map(Some)
        .map_err(|_| "저장된 Google 연결 정보를 읽지 못했습니다. 다시 연결해 주세요.".into())
}

fn store(space: Space, keys: &Keys) -> Result<(), String> {
    let text = serde_json::to_string(keys).map_err(|err| err.to_string())?;
    secrets::set(space, SECRET, &text)
}

fn space_of(window: &WebviewWindow) -> Result<Space, String> {
    Space::from_label(window.label()).ok_or_else(|| "알 수 없는 창입니다.".to_string())
}

#[derive(Serialize)]
pub struct Status {
    /// Whether the Google client's keys are stored, so that signing in again needs no typing.
    known: bool,
    /// Whose Drive it is, while signed in.
    account: Option<String>,
}

#[tauri::command(async)]
pub fn drive_status(window: WebviewWindow) -> Result<Status, String> {
    let keys = keys(space_of(&window)?)?;
    Ok(Status {
        known: keys.is_some(),
        account: keys
            .filter(|keys| !keys.refresh.is_empty())
            .map(|keys| keys.account),
    })
}

/// Opens the browser and ends when the user has agreed there. Without `client`, uses the stored keys.
#[tauri::command(async)]
pub fn drive_connect(
    window: WebviewWindow,
    client: Option<String>,
    secret: Option<String>,
) -> Result<(), String> {
    let space = space_of(&window)?;
    let drives = window.state::<Drives>();
    let keys = match (client, secret) {
        (Some(client), Some(secret)) => {
            let (client, secret) = (client.trim(), secret.trim());
            let plain = |text: &str| !text.is_empty() && text.chars().all(|c| c.is_ascii_graphic());
            if !client.ends_with(".apps.googleusercontent.com") || !plain(client) || !plain(secret)
            {
                return Err("클라이언트 ID나 보안 비밀번호의 형식이 아닙니다. Google 화면에서 복사한 값을 그대로 붙여 넣어 주세요.".into());
            }
            Keys {
                client: client.into(),
                secret: secret.into(),
                refresh: String::new(),
                account: String::new(),
            }
        }
        _ => keys(space)?.ok_or("먼저 클라이언트 ID를 넣어 주세요.")?,
    };
    let attempt = drives.next_attempt(space);
    let sign_in = SignIn::new(&keys.client)?;
    open_link(sign_in.address.clone())?;
    let code = sign_in.code(|| drives.is_current(space, attempt))?;
    let (keys, token) = sign_in.finish(&Google::default(), keys, &code)?;
    store(space, &keys)?;
    drives.tokens.lock().unwrap().insert(space, token);
    Ok(())
}

#[tauri::command]
pub fn drive_cancel(window: WebviewWindow) -> Result<(), String> {
    window.state::<Drives>().next_attempt(space_of(&window)?);
    Ok(())
}

/// The keys go even if Google cannot be told.
#[tauri::command(async)]
pub fn drive_disconnect(window: WebviewWindow) -> Result<(), String> {
    let space = space_of(&window)?;
    let drives = window.state::<Drives>();
    drives.next_attempt(space);
    drives.tokens.lock().unwrap().remove(&space);
    if let Ok(Some(keys)) = keys(space) {
        if !keys.refresh.is_empty() {
            let address = format!("{}/revoke", Google::default().accounts);
            let _ = agent()
                .post(address)
                .send_form([("token", keys.refresh.as_str())]);
        }
    }
    secrets::delete(space, SECRET)
}

#[tauri::command(async)]
pub fn drive_list(
    window: WebviewWindow,
    words: String,
    folder: Option<String>,
) -> Result<Files, String> {
    window
        .state::<Drives>()
        .with(space_of(&window)?, |it| it.list(&words, folder.as_deref()))
}

#[tauri::command(async)]
pub fn drive_read(window: WebviewWindow, id: String) -> Result<Opened, String> {
    window
        .state::<Drives>()
        .with(space_of(&window)?, |it| it.read(&id))
}

#[tauri::command(async)]
pub fn drive_create(
    window: WebviewWindow,
    name: String,
    text: String,
    document: bool,
) -> Result<File, String> {
    window
        .state::<Drives>()
        .with(space_of(&window)?, |it| it.create(&name, &text, document))
}

#[tauri::command(async)]
pub fn drive_update(
    window: WebviewWindow,
    id: String,
    text: String,
    seen: String,
) -> Result<File, String> {
    window
        .state::<Drives>()
        .with(space_of(&window)?, |it| it.update(&id, &text, &seen))
}

/// Puts a copy where the window's agents can read it. Returns its name.
#[tauri::command(async)]
pub fn drive_copy(window: WebviewWindow, id: String) -> Result<String, String> {
    let space = space_of(&window)?;
    let home = window.path().home_dir().map_err(|err| err.to_string())?;
    let opened = window.state::<Drives>().with(space, |it| it.read(&id))?;
    let text = opened.text.ok_or("글로 읽을 수 없는 파일입니다.")?;
    keep_copy(&SpaceDirs::new(&home, space), &opened.file, &text)
}

/// The space's programs can change the folder, so a link out of it is refused, and nothing that is
/// there already is replaced.
pub fn keep_copy(dirs: &SpaceDirs, file: &File, text: &str) -> Result<String, String> {
    let failed = |err: io::Error| format!("파일을 가져오지 못했습니다: {err}");
    let folder = dirs.artifacts.canonicalize().map_err(failed)?;
    if !folder.starts_with(dirs.root.canonicalize().map_err(failed)?) {
        return Err("Artifacts 폴더가 창 밖을 가리켜 가져오지 않았습니다.".into());
    }
    let html = file.mime == "text/html";
    let ending = if html { "html" } else { "md" };
    let stem = if file.is_text() {
        file.name.rsplit_once('.').map_or(&*file.name, |it| it.0)
    } else {
        &file.name
    };
    let plain: String = stem
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || " -_".contains(c) {
                c
            } else {
                ' '
            }
        })
        .take(60)
        .collect();
    let plain = plain.split_whitespace().collect::<Vec<_>>().join(" ");
    let base = format!("Drive {plain}");
    for count in 1..100 {
        let name = match count {
            1 => format!("{}.{ending}", base.trim()),
            _ => format!("{} ({count}).{ending}", base.trim()),
        };
        let made = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(folder.join(&name));
        match made {
            Ok(mut made) => {
                made.write_all(text.as_bytes()).map_err(failed)?;
                return Ok(name);
            }
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {}
            Err(err) => return Err(failed(err)),
        }
    }
    Err("같은 이름의 파일이 너무 많습니다.".into())
}
