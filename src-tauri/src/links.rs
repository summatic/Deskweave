//! Opens links in the user's default browser.

use std::process::{Command, Stdio};
use std::thread;

use tauri::Url;

/// Only https, because `open` would also start apps and open files.
///
/// This runs outside the space's limits on purpose: the browser is not part of the space.
#[tauri::command(async)]
pub fn open_link(url: String) -> Result<(), String> {
    let url = web_address(&url).ok_or("https 링크만 열 수 있습니다.")?;
    open(url.as_str())
}

/// Opens what a port of this Mac serves.
pub(crate) fn open_local(port: u16) -> Result<(), String> {
    open(&format!("http://localhost:{port}"))
}

fn open(url: &str) -> Result<(), String> {
    let program = if cfg!(target_os = "macos") {
        "/usr/bin/open"
    } else {
        "xdg-open"
    };
    let mut child = Command::new(program)
        .arg(url)
        .stdin(Stdio::null())
        .spawn()
        .map_err(|err| format!("브라우저를 열지 못했습니다: {err}"))?;
    thread::spawn(move || child.wait());
    Ok(())
}

fn web_address(url: &str) -> Option<Url> {
    Url::parse(url).ok().filter(|url| url.scheme() == "https")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_https_links_open() {
        assert!(web_address("https://github.com/a/b/pull/1").is_some());
        for url in [
            "http://github.com",
            "file:///Applications/Calculator.app",
            "slack://open",
            "-a Calculator",
            "/Applications",
        ] {
            assert!(web_address(url).is_none(), "{url}");
        }
    }
}
