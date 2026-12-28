//! The pull requests and issues that need the user, read with the space's own GitHub token.
//!
//! The page sends a token in once and never gets it back.

use std::thread;
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use tauri::WebviewWindow;
use ureq::http::Response;
use ureq::tls::{RootCerts, TlsConfig};
use ureq::{Agent, Body, RequestBuilder};

use crate::secrets;
use crate::space::Space;

pub(crate) const API: &str = "https://api.github.com";
const SECRET: &str = "github-token";
const PAGE_SIZE: u8 = 30;
const MOST_LOG_BYTES: u64 = 64 * 1024 * 1024;

// GitHub App logins, planned for later, reject a search that mixes pull requests and issues.
const REVIEW_REQUESTS: &str = "is:open is:pr archived:false review-requested:@me";
const MY_PULLS: &str = "is:open is:pr archived:false author:@me";
const ASSIGNED_ISSUES: &str = "is:open is:issue archived:false assignee:@me";

#[derive(Debug, PartialEq, Serialize)]
#[serde(
    tag = "state",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Inbox {
    SignedOut,
    /// GitHub no longer accepts the stored token.
    Expired,
    Ready {
        login: String,
        review_requests: Section,
        my_pulls: Section,
        assigned_issues: Section,
    },
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Section {
    /// Can be larger than the number of items, because only the first page is read.
    total: u64,
    /// GitHub stopped searching early, so items may be missing.
    incomplete: bool,
    items: Vec<Item>,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    title: String,
    url: String,
    repo: String,
    number: u64,
    draft: bool,
    /// Empty for an account that no longer exists.
    author: String,
    labels: Vec<String>,
    comments: u64,
    updated_at: String,
}

#[derive(Debug, PartialEq)]
pub enum ApiError {
    Unauthorized,
    Other(String),
}

impl From<ApiError> for String {
    fn from(err: ApiError) -> Self {
        match err {
            ApiError::Unauthorized => "GitHub가 이 토큰을 받아들이지 않습니다.".to_string(),
            ApiError::Other(message) => message,
        }
    }
}

#[derive(Deserialize)]
struct User {
    login: String,
}

#[derive(Deserialize)]
struct SearchResult {
    total_count: u64,
    incomplete_results: bool,
    items: Vec<SearchItem>,
}

#[derive(Deserialize)]
struct SearchItem {
    title: String,
    html_url: String,
    repository_url: String,
    number: u64,
    #[serde(default)]
    draft: bool,
    user: Option<User>,
    #[serde(default)]
    labels: Vec<Label>,
    #[serde(default)]
    comments: u64,
    updated_at: String,
}

#[derive(Deserialize)]
struct Label {
    name: String,
}

impl From<SearchResult> for Section {
    fn from(result: SearchResult) -> Self {
        Self {
            total: result.total_count,
            incomplete: result.incomplete_results,
            items: result.items.into_iter().map(Item::from).collect(),
        }
    }
}

impl From<SearchItem> for Item {
    fn from(item: SearchItem) -> Self {
        let repo = item
            .repository_url
            .split_once("/repos/")
            .map_or("", |(_, repo)| repo)
            .to_string();
        Self {
            title: item.title,
            url: item.html_url,
            repo,
            number: item.number,
            draft: item.draft,
            author: item.user.map(|user| user.login).unwrap_or_default(),
            labels: item.labels.into_iter().map(|label| label.name).collect(),
            comments: item.comments,
            updated_at: item.updated_at,
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Refusal {
    message: String,
    errors: Vec<RefusalDetail>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct RefusalDetail {
    message: Option<String>,
}

pub struct Client {
    agent: Agent,
    api: String,
    authorization: String,
}

impl Client {
    /// `api` is a parameter so that tests can use a local server.
    pub fn new(api: &str, token: &str) -> Self {
        // The system's certificates, because company networks often add their own.
        let tls = TlsConfig::builder()
            .root_certs(RootCerts::PlatformVerifier)
            .build();
        let agent = Agent::config_builder()
            .tls_config(tls)
            .proxy(crate::network::proxy())
            .timeout_global(Some(Duration::from_secs(20)))
            .http_status_as_error(false)
            .user_agent("deskweave")
            .build()
            .into();
        Self {
            agent,
            api: api.to_string(),
            authorization: format!("Bearer {token}"),
        }
    }

    pub(crate) fn get<T: DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, &str)],
    ) -> Result<T, ApiError> {
        read(self.fetch(path, query)?)
    }

    /// For answers that are plain text. It may come from another address, which does not get the token.
    pub(crate) fn text(&self, path: &str) -> Result<String, ApiError> {
        let mut response = self.fetch(path, &[])?;
        let body = response.body_mut().with_config().limit(MOST_LOG_BYTES);
        body.lossy_utf8(true)
            .read_to_string()
            .map_err(|err| ApiError::Other(format!("GitHub 응답을 읽지 못했습니다: {err}")))
    }

    pub(crate) fn post<T: DeserializeOwned>(
        &self,
        path: &str,
        body: &impl Serialize,
    ) -> Result<T, ApiError> {
        let request = self.agent.post(format!("{}{path}", self.api));
        read(accepted(self.signed(request).send_json(body))?)
    }

    fn fetch(&self, path: &str, query: &[(&str, &str)]) -> Result<Response<Body>, ApiError> {
        let request = self.agent.get(format!("{}{path}", self.api));
        let request = request.query_pairs(query.iter().copied());
        accepted(self.signed(request).call())
    }

    fn signed<B>(&self, request: RequestBuilder<B>) -> RequestBuilder<B> {
        request
            .header("Accept", "application/vnd.github+json")
            .header("Authorization", &self.authorization)
            .header("X-GitHub-Api-Version", "2022-11-28")
    }

    pub fn login(&self) -> Result<String, ApiError> {
        self.get::<User>("/user", &[]).map(|user| user.login)
    }

    fn search(&self, query: &str) -> Result<Section, ApiError> {
        let per_page = PAGE_SIZE.to_string();
        let query = [("q", query), ("sort", "updated"), ("per_page", &per_page)];
        self.get::<SearchResult>("/search/issues", &query)
            .map(Section::from)
    }

    pub fn inbox(&self) -> Result<Inbox, ApiError> {
        let result = thread::scope(|scope| {
            let login = scope.spawn(|| self.login());
            let [reviews, pulls, issues] = [REVIEW_REQUESTS, MY_PULLS, ASSIGNED_ISSUES]
                .map(|query| scope.spawn(move || self.search(query)));
            Ok(Inbox::Ready {
                login: login.join().unwrap()?,
                review_requests: reviews.join().unwrap()?,
                my_pulls: pulls.join().unwrap()?,
                assigned_issues: issues.join().unwrap()?,
            })
        });
        match result {
            Err(ApiError::Unauthorized) => Ok(Inbox::Expired),
            other => other,
        }
    }
}

fn accepted(answer: Result<Response<Body>, ureq::Error>) -> Result<Response<Body>, ApiError> {
    let mut response =
        answer.map_err(|err| ApiError::Other(format!("GitHub에 연결하지 못했습니다: {err}")))?;
    let header = |name| response.headers().get(name).and_then(|v| v.to_str().ok());
    match response.status().as_u16() {
        200 | 201 => Ok(response),
        401 => Err(ApiError::Unauthorized),
        403 | 429
            if header("x-ratelimit-remaining") == Some("0") || header("retry-after").is_some() =>
        {
            Err(ApiError::Other(
                "GitHub 요청 한도에 닿았습니다. 잠시 뒤 다시 시도해 주세요.".to_string(),
            ))
        }
        status => {
            let said: Refusal = response.body_mut().read_json().unwrap_or_default();
            let details = said.errors.into_iter().filter_map(|it| it.message);
            let said: Vec<String> = Some(said.message).into_iter().chain(details).collect();
            Err(ApiError::Other(format!(
                "GitHub가 오류 {status}을(를) 보냈습니다. {}",
                said.join(" ")
            )))
        }
    }
}

fn read<T: DeserializeOwned>(mut response: Response<Body>) -> Result<T, ApiError> {
    let answer = response.body_mut().read_json();
    answer.map_err(|err| ApiError::Other(format!("GitHub 응답을 읽지 못했습니다: {err}")))
}

/// The space's GitHub token, or `None` when the space is not connected. Never return it to a page.
pub fn token(space: Space) -> Result<Option<String>, String> {
    secrets::get(space, SECRET)
}

pub(crate) fn space_of(window: &WebviewWindow) -> Result<Space, String> {
    Space::from_label(window.label()).ok_or_else(|| "알 수 없는 창입니다.".to_string())
}

#[tauri::command(async)]
pub fn github_inbox(window: WebviewWindow) -> Result<Inbox, String> {
    match token(space_of(&window)?)? {
        Some(token) => Ok(Client::new(API, &token).inbox()?),
        None => Ok(Inbox::SignedOut),
    }
}

/// Stores the token only after GitHub has accepted it.
#[tauri::command(async)]
pub fn github_connect(window: WebviewWindow, token: String) -> Result<(), String> {
    let space = space_of(&window)?;
    keep_token(space, SECRET, &token)
}

pub(crate) fn keep_token(space: Space, secret: &str, token: &str) -> Result<(), String> {
    let token = token.trim();
    if token.is_empty() || !token.chars().all(|c| c.is_ascii_graphic()) {
        return Err("토큰 형식이 아닙니다. GitHub에서 복사한 값을 그대로 붙여 넣어 주세요.".into());
    }
    Client::new(API, token).login()?;
    secrets::set(space, secret, token)
}

#[tauri::command(async)]
pub fn github_disconnect(window: WebviewWindow) -> Result<(), String> {
    secrets::delete(space_of(&window)?, SECRET)
}
