//! How this Mac reaches the internet: the proxy of a company network, and whether the services that
//! the app and its agents need answer.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::RwLock;
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{Manager, WebviewWindow};
use ureq::tls::{RootCerts, TlsConfig};

use crate::space::replace_file;

const CHECK_TIMEOUT: Duration = Duration::from_secs(10);
/// What never goes through the proxy, which would not find this Mac.
const DIRECT: &str = "localhost,127.0.0.1,::1";
const SERVICES: [(&str, &str); 5] = [
    ("Claude", "https://api.anthropic.com"),
    ("Codex", "https://chatgpt.com"),
    ("GitHub", "https://api.github.com"),
    ("Slack", "https://slack.com"),
    ("Google Drive", "https://www.googleapis.com"),
];

/// For both windows, because they are on the same network.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Network {
    /// Empty for what the app was started with, which is none for an app opened from the Finder.
    pub proxy: String,
    /// More names that do not go through it, with commas between them.
    pub direct: String,
}

/// For the app's own requests, whose clients know neither the window nor the home folder.
static PROXY: RwLock<Option<ureq::Proxy>> = RwLock::new(None);

impl Network {
    pub fn of(home: &Path) -> Self {
        let Ok(bytes) = fs::read(file(home)) else {
            return Self::default();
        };
        serde_json::from_slice(&bytes)
            .inspect_err(|err| eprintln!("{}: {err}", file(home).display()))
            .unwrap_or_default()
    }

    pub fn save(&self, home: &Path) -> Result<(), String> {
        let tidy = Self {
            proxy: self.proxy.trim().trim_end_matches('/').to_string(),
            direct: names(&self.direct).join(","),
        };
        if !tidy.proxy.is_empty() && !is_proxy(&tidy.proxy) {
            return Err(
                "프록시는 http://주소:포트 형식으로 적어 주세요. 비밀번호가 든 주소는 저장하지 않습니다."
                    .into(),
            );
        }
        if names(&tidy.direct).iter().any(|name| !is_name(name)) {
            return Err("프록시를 거치지 않을 주소를 쉼표로 나눠 적어 주세요.".into());
        }
        let json = serde_json::to_vec_pretty(&tidy).map_err(|err| err.to_string())?;
        fs::create_dir_all(file(home).parent().expect("the file is in a folder"))
            .and_then(|()| replace_file(&file(home), &json))
            .map_err(|err| format!("설정을 저장하지 못했습니다: {err}"))?;
        load(home);
        Ok(())
    }
}

fn file(home: &Path) -> PathBuf {
    home.join("Deskweave").join("settings").join("network.json")
}

fn names(list: &str) -> Vec<&str> {
    let names = list.split([',', ' ']).map(str::trim);
    names.filter(|name| !name.is_empty()).collect()
}

fn is_name(name: &str) -> bool {
    name.chars()
        .all(|c| c.is_ascii_alphanumeric() || "._-:*/".contains(c))
}

/// Agents get the address in their environment, so one with a password in it is refused.
fn is_proxy(address: &str) -> bool {
    let Some(rest) = address.strip_prefix("http://") else {
        return false;
    };
    let Some((host, port)) = rest.rsplit_once(':') else {
        return false;
    };
    !host.is_empty()
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
        && port.parse::<u16>().is_ok_and(|port| port > 0)
}

/// Uses what is saved for the requests that begin from now on.
pub fn load(home: &Path) {
    let Network { proxy, direct } = Network::of(home);
    let made = (!proxy.is_empty())
        .then(|| {
            let (host, port) = proxy.strip_prefix("http://")?.rsplit_once(':')?;
            let mut builder = ureq::Proxy::builder(ureq::ProxyProtocol::Http)
                .host(host)
                .port(port.parse().ok()?);
            for name in names(DIRECT).into_iter().chain(names(&direct)) {
                builder = builder.no_proxy(name);
            }
            builder.build().ok()
        })
        .flatten();
    *PROXY.write().unwrap_or_else(|err| err.into_inner()) = made;
}

pub(crate) fn proxy() -> Option<ureq::Proxy> {
    let chosen = PROXY.read().unwrap_or_else(|err| err.into_inner()).clone();
    chosen.or_else(ureq::Proxy::try_from_env)
}

/// For the programs that the app starts. Programs disagree about the case of these names.
pub fn proxy_env(home: &Path) -> Vec<(&'static str, String)> {
    let Network { proxy, direct } = Network::of(home);
    if proxy.is_empty() {
        return Vec::new();
    }
    let direct = [names(DIRECT), names(&direct)].concat().join(",");
    ["HTTPS_PROXY", "https_proxy", "HTTP_PROXY", "http_proxy"]
        .map(|name| (name, proxy.clone()))
        .into_iter()
        .chain(["NO_PROXY", "no_proxy"].map(|name| (name, direct.clone())))
        .collect()
}

#[derive(Debug, Serialize)]
pub struct Reached {
    name: &'static str,
    /// Why it did not answer.
    problem: Option<String>,
}

/// Any answer counts, also a refusal: these requests carry no account.
fn check() -> Vec<Reached> {
    let tls = TlsConfig::builder()
        .root_certs(RootCerts::PlatformVerifier)
        .build();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .proxy(proxy())
        .timeout_global(Some(CHECK_TIMEOUT))
        .http_status_as_error(false)
        .max_redirects(0)
        .max_redirects_will_error(false)
        .build()
        .into();
    let asked = SERVICES.map(|(name, url)| {
        let agent = agent.clone();
        (name, thread::spawn(move || agent.get(url).call()))
    });
    asked
        .into_iter()
        .map(|(name, answer)| Reached {
            name,
            problem: match answer.join() {
                Ok(Ok(_)) => None,
                Ok(Err(err)) => Some(err.to_string()),
                Err(_) => Some("확인하지 못했습니다.".into()),
            },
        })
        .collect()
}

fn home_of(window: &WebviewWindow) -> Result<PathBuf, String> {
    window.path().home_dir().map_err(|err| err.to_string())
}

#[tauri::command(async)]
pub fn network(window: WebviewWindow) -> Result<Network, String> {
    Ok(Network::of(&home_of(&window)?))
}

/// Runs on the main thread on purpose: async commands could save an older choice last.
#[tauri::command]
pub fn save_network(window: WebviewWindow, network: Network) -> Result<(), String> {
    network.save(&home_of(&window)?)
}

#[tauri::command(async)]
pub fn network_check() -> Vec<Reached> {
    check()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_proxy_reaches_programs_and_requests() {
        let home = std::env::temp_dir().join(format!("dw-network-{}", std::process::id()));
        assert!(proxy_env(&home).is_empty());
        let save = |proxy: &str, direct: &str| {
            Network {
                proxy: proxy.into(),
                direct: direct.into(),
            }
            .save(&home)
        };
        for wrong in [
            "proxy.corp:8080",
            "http://proxy.corp",
            "http://me:secret@proxy.corp:8080",
            "socks5://proxy.corp:1080",
            "http://proxy.corp:0",
        ] {
            assert!(save(wrong, "").is_err(), "{wrong}");
        }
        assert!(save("http://proxy.corp:8080", "a;b").is_err());
        save(" http://proxy.corp:8080/ ", "git.corp, *.lab").unwrap();
        let env = proxy_env(&home);
        let value = |name: &str| env.iter().find(|it| it.0 == name).unwrap().1.as_str();
        assert_eq!(value("https_proxy"), "http://proxy.corp:8080");
        assert_eq!(value("NO_PROXY"), "localhost,127.0.0.1,::1,git.corp,*.lab");
        assert_eq!(proxy().unwrap().host(), "proxy.corp");
        save("", "").unwrap();
        assert!(proxy_env(&home).is_empty());
        fs::remove_dir_all(&home).unwrap();
    }
}
