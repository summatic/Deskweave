//! The Android virtual device that KakaoTalk runs in. It is driven with adb and mobilecli, which the
//! user installs. Both can press anything, so agents get neither: see `closed_to_agents`.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;

use super::screen::Element;
use crate::accounts;
use crate::herdr::find_program;
use crate::space::SpaceDirs;

/// The device has to have this name, so that no other device is ever touched.
pub const DEVICE: &str = "deskweave-kakao";
const APP: &str = "com.kakao.talk";
/// What mobilecli's helper in the device listens on.
const HELPER: &str = "localabstract:mobilecli-server";
/// Where this Mac reaches the helper. mobilecli takes a free port, which agents could reach.
const HELPER_PORT: u16 = 7813;
const ADB_PORT: u16 = 5037;
/// The consoles and adb ports of all emulators, and what they add for gRPC.
const EMULATOR_PORTS: std::ops::RangeInclusive<u16> = 5554..=5585;
const GRPC: u16 = 3000;

const TIMEOUT: Duration = Duration::from_secs(20);
const POLL: Duration = Duration::from_millis(20);

/// What the app does with the device. The tests have a stand-in.
pub trait Phone: Send {
    /// Shows KakaoTalk, and starts the device first if it is off.
    fn open(&mut self) -> Result<(), String>;
    fn screen(&mut self) -> Result<Element, String>;
    fn tap(&mut self, x: i64, y: i64) -> Result<(), String>;
    /// Replaces the text of the field that was tapped last.
    fn fill(&mut self, text: &str) -> Result<(), String>;
    fn back(&mut self) -> Result<(), String>;
    /// Gives the screen time to change.
    fn rest(&mut self) {
        thread::sleep(Duration::from_millis(300));
    }
}

/// Folders and ports with which a program could drive the device past the user's approval, or read
/// the conversations from its disk. Nothing until the device was made.
pub fn closed_to_agents(home: &Path) -> (Vec<PathBuf>, Vec<u16>) {
    let disk = home.join(format!(".android/avd/{DEVICE}.avd"));
    if !disk.is_dir() {
        return Default::default();
    }
    let grpc = EMULATOR_PORTS.map(|port| port + GRPC);
    let ports = [ADB_PORT, HELPER_PORT].into_iter();
    (
        vec![disk, home.join(".mobilecli")],
        ports.chain(EMULATOR_PORTS).chain(grpc).collect(),
    )
}

pub struct VirtualPhone {
    home: PathBuf,
    /// Programs that are installed with Node need it in PATH.
    path: String,
    sdk: PathBuf,
}

impl VirtualPhone {
    pub fn new(home: &Path, dirs: &SpaceDirs) -> Result<Self, String> {
        let sdk = std::env::var_os("ANDROID_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join("Library/Android/sdk"));
        Ok(Self {
            home: home.to_path_buf(),
            path: accounts::login_path(dirs)?,
            sdk,
        })
    }

    fn adb(&self, args: &[&str]) -> Result<String, String> {
        let own = self.sdk.join("platform-tools/adb");
        let adb = Some(own)
            .filter(|adb| adb.is_file())
            .or_else(|| find_program("adb", &self.home))
            .ok_or("adb를 찾지 못했습니다. Android Studio를 먼저 설치해 주세요.")?;
        let mut command = Command::new(adb);
        command.args(args);
        let (worked, text) = run(command, "adb")?;
        match worked {
            true => Ok(text),
            false => Err("가상 기기와 연결하지 못했습니다.".into()),
        }
    }

    /// How adb calls the device, if it is on.
    fn serial(&self) -> Result<Option<String>, String> {
        let devices = self.adb(&["devices"])?;
        let emulators = devices.lines().filter_map(|line| {
            let (serial, state) = line.split_once('\t')?;
            (serial.starts_with("emulator-") && state.trim() == "device").then_some(serial)
        });
        for serial in emulators {
            let name = self.adb(&["-s", serial, "shell", "getprop", "ro.boot.qemu.avd_name"]);
            if name.is_ok_and(|name| name.trim() == DEVICE) {
                return Ok(Some(serial.to_string()));
            }
        }
        Ok(None)
    }

    /// Leads the one way to the helper through the port that agents are kept from.
    fn close_other_ways(&self, serial: &str) -> Result<(), String> {
        let own = format!("tcp:{HELPER_PORT}");
        let ways = self.adb(&["-s", serial, "forward", "--list"])?;
        for other in other_ways(&ways, serial, &own) {
            self.adb(&["-s", serial, "forward", "--remove", other])?;
        }
        self.adb(&["-s", serial, "forward", &own, HELPER]).map(drop)
    }

    /// Runs mobilecli. `words` are taken as they are, also when they look like options.
    fn ask(&mut self, args: &[&str], words: &[&str]) -> Result<Value, String> {
        let serial = self
            .serial()?
            .ok_or("카카오톡용 가상 기기가 꺼져 있습니다.")?;
        let program = std::env::split_paths(&self.path)
            .map(|dir| dir.join("mobilecli"))
            .find(|file| file.is_file())
            .ok_or("mobilecli를 찾지 못했습니다. 터미널에서 npm install -g mobilecli@1.0.29로 설치해 주세요.")?;
        self.close_other_ways(&serial)?;
        let mut command = Command::new(program);
        command
            .args(args)
            .args(["--device", DEVICE, "--"])
            .args(words)
            .env("PATH", &self.path)
            .env("ANDROID_HOME", &self.sdk);
        let answer = run(command, "mobilecli");
        self.close_other_ways(&serial)?;
        let (worked, text) = answer?;
        let answer: Value = serde_json::from_str(&text).unwrap_or_default();
        if !worked || answer["status"] != "ok" {
            let reason = answer["error"].as_str().unwrap_or("알 수 없는 답");
            return Err(format!("가상 기기를 조작하지 못했습니다: {reason}"));
        }
        Ok(answer["data"].clone())
    }
}

impl Phone for VirtualPhone {
    fn open(&mut self) -> Result<(), String> {
        if self.serial()?.is_some() {
            return self.ask(&["apps", "launch", APP], &[]).map(drop);
        }
        let program = self.sdk.join("emulator/emulator");
        let mut emulator = Command::new(&program)
            .args(["-avd", DEVICE])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|err| format!("{}를 실행하지 못했습니다: {err}", program.display()))?;
        thread::spawn(move || emulator.wait());
        Ok(())
    }

    fn screen(&mut self) -> Result<Element, String> {
        let data = self.ask(&["dump", "ui"], &[])?;
        let children = match &data["elements"] {
            Value::Null => Vec::new(),
            elements => serde_json::from_value(elements.clone())
                .map_err(|err| format!("화면을 읽지 못했습니다: {err}"))?,
        };
        Ok(Element {
            children,
            ..Element::default()
        })
    }

    fn tap(&mut self, x: i64, y: i64) -> Result<(), String> {
        self.ask(&["io", "tap"], &[&format!("{x},{y}")]).map(drop)
    }

    fn fill(&mut self, text: &str) -> Result<(), String> {
        self.ask(&["io", "fill"], &[text]).map(drop)
    }

    fn back(&mut self) -> Result<(), String> {
        self.ask(&["io", "button"], &["BACK"]).map(drop)
    }
}

/// The local ends of all ways to the helper but `own`, from `adb forward --list`.
fn other_ways<'a>(list: &'a str, serial: &str, own: &str) -> Vec<&'a str> {
    list.lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let way = (parts.next()?, parts.next()?, parts.next()?);
            (way.0 == serial && way.2 == HELPER && way.1 != own).then_some(way.1)
        })
        .collect()
}

/// Returns whether the program was content, and what it printed.
fn run(mut command: Command, name: &str) -> Result<(bool, String), String> {
    let failed = |err: std::io::Error| format!("{name}를 실행하지 못했습니다: {err}");
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(failed)?;
    let mut stdout = child.stdout.take().expect("stdout is piped");
    let printed = Arc::new(Mutex::new(Vec::new()));
    let (ended, end) = mpsc::channel();
    let kept = printed.clone();
    thread::spawn(move || {
        let mut part = [0; 8192];
        while let Ok(length @ 1..) = stdout.read(&mut part) {
            kept.lock().unwrap().extend_from_slice(&part[..length]);
        }
        let _ = ended.send(());
    });
    let deadline = Instant::now() + TIMEOUT;
    let status = loop {
        if let Some(status) = child.try_wait().map_err(failed)? {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("{name}가 제때 답하지 않았습니다."));
        }
        thread::sleep(POLL);
    };
    // Both leave a server running, which may keep the pipe open.
    let _ = end.recv_timeout(Duration::from_secs(1));
    let printed = String::from_utf8_lossy(&printed.lock().unwrap()).into_owned();
    Ok((status.success(), printed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_ways_to_this_devices_helper_are_closed() {
        let list = "emulator-5554 tcp:41295 localabstract:mobilecli-server\n\
                    emulator-5554 tcp:7813 localabstract:mobilecli-server\n\
                    emulator-5554 tcp:9000 tcp:9000\n\
                    emulator-5556 tcp:41296 localabstract:mobilecli-server\n";
        assert_eq!(other_ways(list, "emulator-5554", "tcp:7813"), ["tcp:41295"]);
    }

    #[test]
    fn a_server_left_behind_does_not_hold_up_the_answer() {
        let mut command = Command::new("sh");
        command.args(["-c", "echo done; sleep 30 & exit 3"]);
        let started = Instant::now();
        assert_eq!(run(command, "sh").unwrap(), (false, "done\n".into()));
        assert!(started.elapsed() < Duration::from_secs(10));
    }
}
