//! Reads the inbox from a local server that answers like GitHub.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::thread;

use deskweave_lib::github::{ApiError, Client, Inbox};
use serde_json::json;

const TOKEN: &str = "github_pat_test";

/// Answers every request with `answer(path and query)`: a status line, extra headers and a body.
fn serve(answer: fn(&str) -> (&'static str, &'static str, String)) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
            let request = lines.next().unwrap().unwrap();
            let headers: Vec<String> = lines
                .map(Result::unwrap)
                .take_while(|line| !line.is_empty())
                .collect();
            let authorized = headers.iter().any(|line| {
                line.split_once(": ").is_some_and(|(name, value)| {
                    name.eq_ignore_ascii_case("authorization") && value == format!("Bearer {TOKEN}")
                })
            });
            let (status, extra, body) = if authorized {
                answer(request.split(' ').nth(1).unwrap())
            } else {
                ("401 Unauthorized", "", "{}".to_string())
            };
            let length = body.len();
            write!(
                stream,
                "HTTP/1.1 {status}\r\n{extra}Content-Length: {length}\r\nConnection: close\r\n\r\n{body}"
            )
            .unwrap();
        }
    });
    address
}

fn github(path: &str) -> (&'static str, &'static str, String) {
    let item = |number: u64, title: &str, kind: &str| {
        json!({
            "title": title,
            "html_url": format!("https://github.com/acme/app/{kind}/{number}"),
            "repository_url": "https://api.github.com/repos/acme/app",
            "number": number,
            "draft": number == 2,
            // The account of the third one is gone.
            "user": (number != 3).then(|| json!({"login": "hubot"})),
            "labels": [{"name": "bug", "color": "d73a4a"}],
            "comments": 4,
            "updated_at": "2026-12-23T01:00:00Z",
        })
    };
    let result = |total: u64, items| json!({"total_count": total, "incomplete_results": false, "items": items});
    let body = if path == "/user" {
        json!({"login": "octocat"})
    } else if path.contains("review-requested") {
        result(40, vec![item(1, "검토할 PR", "pull")])
    } else if path.contains("author") {
        result(1, vec![item(2, "내 PR", "pull")])
    } else if path.contains("assignee") {
        // Issues have no `draft` field.
        let mut issue = item(3, "내 이슈", "issues");
        issue.as_object_mut().unwrap().remove("draft");
        result(1, vec![issue])
    } else {
        panic!("unexpected request: {path}");
    };
    ("200 OK", "", body.to_string())
}

#[test]
fn inbox_groups_what_needs_the_user() {
    let inbox = Client::new(&serve(github), TOKEN).inbox().unwrap();
    let item = |number: u64, title: &str, kind: &str, draft: bool| {
        json!({
            "title": title,
            "url": format!("https://github.com/acme/app/{kind}/{number}"),
            "repo": "acme/app",
            "number": number,
            "draft": draft,
            "author": if number == 3 { "" } else { "hubot" },
            "labels": ["bug"],
            "comments": 4,
            "updatedAt": "2026-12-23T01:00:00Z",
        })
    };
    assert_eq!(
        serde_json::to_value(inbox).unwrap(),
        json!({
            "state": "ready",
            "login": "octocat",
            "reviewRequests": {"total": 40, "incomplete": false, "items": [item(1, "검토할 PR", "pull", false)]},
            "myPulls": {"total": 1, "incomplete": false, "items": [item(2, "내 PR", "pull", true)]},
            "assignedIssues": {"total": 1, "incomplete": false, "items": [item(3, "내 이슈", "issues", false)]},
        })
    );
}

#[test]
fn a_rejected_token_asks_for_a_new_one() {
    let client = Client::new(&serve(github), "revoked");
    assert_eq!(client.login(), Err(ApiError::Unauthorized));
    assert_eq!(client.inbox(), Ok(Inbox::Expired));
}

#[test]
fn the_rate_limit_is_an_error_and_not_a_sign_out() {
    let limited = |_: &str| {
        let extra = "X-RateLimit-Remaining: 0\r\n";
        ("403 Forbidden", extra, "{}".to_string())
    };
    let result = Client::new(&serve(limited), TOKEN).inbox();
    assert!(matches!(result, Err(ApiError::Other(message)) if message.contains("한도")));
}
