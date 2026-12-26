//! One SSH connection that everything else shares, with the ports that it carries.

use std::fs;
use std::io::{BufRead, BufReader};
use std::process::{Child, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use super::far::{output_of, Far};

/// Longer than `ssh` itself waits, which then says why it gave up.
const OPEN_TIMEOUT: Duration = Duration::from_secs(30);
/// A connection that breaks without a word, as when the Mac changes networks, is noticed in 15
/// seconds. Until then whatever uses it waits.
const OPTIONS: [&str; 12] = [
    "-o",
    "ServerAliveInterval=5",
    "-o",
    "ServerAliveCountMax=3",
    "-o",
    "ControlMaster=yes",
    // The user's settings could send it to the background, where its end would go unseen.
    "-o",
    "ControlPersist=no",
    "-o",
    "ExitOnForwardFailure=no",
    "-o",
    "Compression=yes",
];

pub struct Link {
    far: Far,
    child: Child,
    said: Arc<Mutex<String>>,
}

impl Link {
    pub fn open(far: &Far, ports: &[u16]) -> Result<Self, String> {
        // The first value of an option counts, and `far` says that it only shares.
        let mut command = Far {
            socket: None,
            ..far.clone()
        }
        .ssh();
        let socket = far.socket.as_ref().expect("the link has a socket");
        let path = socket.to_string_lossy().replace('%', "%%");
        command
            .args(OPTIONS)
            .args(["-o", &format!("ControlPath={path}"), "-N"]);
        for port in ports {
            // `localhost` there, because some servers listen on IPv6 only.
            command.args(["-L", &format!("127.0.0.1:{port}:localhost:{port}")]);
        }
        let mut child = command
            .args(["--", &far.host])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|err| format!("ssh 실행 실패: {err}"))?;
        let said = Arc::new(Mutex::new(String::new()));
        let errors = child.stderr.take().expect("stderr is piped");
        let heard = said.clone();
        let reader = thread::spawn(move || {
            for line in BufReader::new(errors).lines().map_while(Result::ok) {
                let mut said = heard.lock().unwrap();
                // Enough to tell why, however long the connection stays.
                if said.len() > 2000 {
                    said.clear();
                }
                said.push_str(line.trim());
                said.push('\n');
            }
        });
        let mut link = Self {
            far: far.clone(),
            child,
            said,
        };
        let deadline = Instant::now() + OPEN_TIMEOUT;
        while Instant::now() < deadline {
            if !link.is_open() {
                let _ = reader.join();
                return Err(explain(&link.said.lock().unwrap(), &far.host));
            }
            if socket.exists() && ask(far, "check") {
                return Ok(link);
            }
            thread::sleep(Duration::from_millis(100));
        }
        Err(format!("{}가 응답하지 않습니다.", far.host))
    }

    pub fn is_open(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    pub fn last_words(&self) -> String {
        let said = self.said.lock().unwrap();
        said.lines().last().unwrap_or_default().to_string()
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(socket) = &self.far.socket {
            let _ = fs::remove_file(socket);
        }
    }
}

fn ask(far: &Far, what: &str) -> bool {
    output_of(far.ssh().args(["-O", what, "--", &far.host])).is_ok()
}

/// Ends the connection, also one that an app that crashed left behind.
pub fn close(far: &Far) {
    let Some(socket) = far.socket.as_ref().filter(|socket| socket.exists()) else {
        return;
    };
    ask(far, "exit");
    let _ = fs::remove_file(socket);
}

/// What the user can do about it. `ssh` says it for people who know SSH.
fn explain(said: &str, host: &str) -> String {
    let hint = [
        (
            "IDENTIFICATION HAS CHANGED",
            format!("{host}의 지문이 전에 접속했을 때와 다릅니다. 그 컴퓨터를 다시 설치한 것이 맞으면 Mac의 터미널 앱에서 `ssh-keygen -R {host}`를 실행하고 다시 접속해 주세요."),
        ),
        (
            "Host key verification failed",
            format!("처음 접속하는 컴퓨터입니다. Mac의 터미널 앱에서 `ssh {host}`로 한 번 접속해 지문을 확인해 주세요."),
        ),
        (
            "Permission denied",
            format!("비밀번호 없이 접속되어야 합니다. Mac의 터미널 앱에서 `ssh-copy-id {host}`로 SSH 키를 등록해 주세요."),
        ),
        (
            "Could not resolve hostname",
            format!("{host}를 찾지 못했습니다. 이름과 네트워크, VPN 연결을 확인해 주세요."),
        ),
        (
            "Connection refused",
            format!("{host}가 SSH 접속을 받지 않습니다. Mac이면 시스템 설정의 공유에서 ‘원격 로그인’을 켜 주세요."),
        ),
        (
            "timed out",
            format!("{host}가 응답하지 않습니다. 켜져 있는지, 네트워크와 VPN 연결을 확인해 주세요."),
        ),
    ]
    .into_iter()
    .find(|(sign, _)| said.contains(sign));
    match hint {
        Some((_, hint)) => hint,
        None => format!("{host}에 접속하지 못했습니다. {}", said.trim())
            .trim()
            .to_string(),
    }
}
