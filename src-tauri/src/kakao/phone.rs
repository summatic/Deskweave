//! KakaoTalk in the Android virtual device. It is driven with adb and mobilecli, which the user
//! installs. Both can press anything, so agents get neither: see `device::sdk::closed_to_agents`.

use std::path::Path;
use std::process::Command;
use std::thread;
use std::time::Duration;

use serde_json::Value;

use super::screen::Element;
use crate::accounts;
use crate::device::sdk::{run, Sdk, DEVICE, HELPER_PORT, KAKAO_TALK};
use crate::space::SpaceDirs;

/// What mobilecli's helper in the device listens on.
const HELPER: &str = "localabstract:mobilecli-server";
/// What the app does with the device. The tests have a stand-in.
pub trait Phone: Send {
    /// Shows KakaoTalk.
    fn open(&mut self) -> Result<(), String>;
    fn screen(&mut self) -> Result<Element, String>;
    fn tap(&mut self, x: i64, y: i64) -> Result<(), String>;
    /// Replaces the text of the field that was tapped last.
    fn fill(&mut self, text: &str) -> Result<(), String>;
    fn back(&mut self) -> Result<(), String>;
    /// What Android writes about each of KakaoTalk's notifications. They stay as they are.
    fn notices(&mut self) -> Result<Vec<String>, String>;
    /// Gives the screen time to change.
    fn rest(&mut self) {
        thread::sleep(Duration::from_millis(300));
    }
}

pub struct VirtualPhone {
    /// Programs that are installed with Node need it in PATH.
    path: String,
    sdk: Sdk,
}

impl VirtualPhone {
    pub fn new(home: &Path, dirs: &SpaceDirs) -> Result<Self, String> {
        Ok(Self {
            path: accounts::login_path(dirs)?,
            sdk: Sdk::new(home),
        })
    }

    /// Leads the one way to the helper through the port that agents are kept from.
    fn close_other_ways(&self, serial: &str) -> Result<(), String> {
        let own = format!("tcp:{HELPER_PORT}");
        let ways = self.sdk.adb(&["-s", serial, "forward", "--list"])?;
        for other in other_ways(&ways, serial, &own) {
            self.sdk
                .adb(&["-s", serial, "forward", "--remove", other])?;
        }
        self.sdk
            .adb(&["-s", serial, "forward", &own, HELPER])
            .map(drop)
    }

    fn mobilecli(&self) -> Result<Command, String> {
        let program = std::env::split_paths(&self.path)
            .map(|dir| dir.join("mobilecli"))
            .find(|file| file.is_file())
            .ok_or("mobilecli를 찾지 못했습니다. 터미널에서 npm install -g mobilecli@1.0.29로 설치해 주세요.")?;
        let mut command = Command::new(program);
        command
            .env("PATH", &self.path)
            .env("ANDROID_HOME", &self.sdk.folder);
        Ok(command)
    }

    /// Runs mobilecli. `words` are taken as they are, also when they look like options.
    fn ask(&mut self, args: &[&str], words: &[&str]) -> Result<Value, String> {
        let serial = self
            .sdk
            .serial()?
            .ok_or("카카오톡용 가상 기기가 꺼져 있습니다.")?;
        let mut command = self.mobilecli()?;
        self.close_other_ways(&serial)?;
        command
            .args(args)
            .args(["--device", DEVICE, "--"])
            .args(words);
        let answer = run(command, "mobilecli");
        self.close_other_ways(&serial)?;
        let (worked, text) = answer.inspect_err(|_| self.start_over())?;
        let answer: Value = serde_json::from_str(&text).unwrap_or_default();
        if !worked || answer["status"] != "ok" {
            self.start_over();
            let reason = answer["error"].as_str().unwrap_or("알 수 없는 답");
            return Err(format!("가상 기기를 조작하지 못했습니다: {reason}"));
        }
        Ok(answer["data"].clone())
    }

    /// Its daemon keeps the connection to a device that was off in the meantime, and then fails until
    /// it ends. The next call starts another one. The failed call is not repeated, because it may have
    /// reached the device.
    fn start_over(&self) {
        if let Ok(mut command) = self.mobilecli() {
            command.args(["daemon", "stop"]);
            let _ = run(command, "mobilecli");
        }
    }
}

impl Phone for VirtualPhone {
    fn open(&mut self) -> Result<(), String> {
        self.ask(&["apps", "launch", KAKAO_TALK], &[]).map(drop)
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

    fn notices(&mut self) -> Result<Vec<String>, String> {
        let Some(serial) = self.sdk.serial()? else {
            return Ok(Vec::new());
        };
        let shell = |command: &str| self.sdk.adb(&["-s", &serial, "shell", command]);
        // One by one, because a message could contain what looks like another notification.
        let keys = shell("cmd notification list")?;
        let keys = keys.lines().map(str::trim).filter(|key| is_of_kakao(key));
        keys.map(|key| shell(&format!("cmd notification get '{key}'")))
            .collect()
    }
}

/// Whether this is the key of one of KakaoTalk's notifications, and safe to give to a shell.
fn is_of_kakao(key: &str) -> bool {
    let plain = |it: char| it.is_ascii_alphanumeric() || "|_.:-".contains(it);
    key.split('|').nth(1) == Some(KAKAO_TALK) && key.chars().all(plain)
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

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    #[test]
    fn a_daemon_that_lost_the_device_is_ended_and_nothing_is_repeated() {
        let home = std::env::temp_dir().join(format!("deskweave-daemon-{}", std::process::id()));
        let program = |file: &str, script: &str| {
            let file = home.join(file);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(&file, format!("#!/bin/sh\n{script}\n")).unwrap();
            fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
        };
        let adb = format!(
            r#"case "$*" in
                devices) printf 'emulator-5584\tdevice\n' ;;
                *avd_name) echo {DEVICE} ;;
            esac"#
        );
        program("platform-tools/adb", &adb);
        let folder = home.display();
        let mobilecli = format!(
            r#"echo "$1 $2" >> {folder}/calls
            [ "$1 $2" = "daemon stop" ] && touch {folder}/fresh
            [ -e {folder}/fresh ] || exit 1
            echo '{{"status":"ok","data":{{"elements":null}}}}'"#
        );
        program("bin/mobilecli", &mobilecli);
        let mut sdk = Sdk::new(&home);
        sdk.folder = home.clone();
        let path = format!("{}:/usr/bin:/bin", home.join("bin").display());
        let mut phone = VirtualPhone { path, sdk };

        let first = phone.screen();
        let second = phone.screen();
        let calls = fs::read_to_string(home.join("calls")).unwrap();
        fs::remove_dir_all(&home).unwrap();
        assert!(first.is_err());
        assert!(second.is_ok(), "{:?}", second.err());
        assert_eq!(calls, "dump ui\ndaemon stop\ndump ui\n");
    }

    #[test]
    fn only_kakaotalks_plain_keys_are_asked_for() {
        assert!(is_of_kakao("0|com.kakao.talk|2|12_34|10190"));
        assert!(!is_of_kakao("0|com.other|2|com.kakao.talk|10190"));
        assert!(!is_of_kakao("0|com.kakao.talk|2|'; reboot '|10190"));
    }

    #[test]
    fn only_the_ways_to_this_devices_helper_are_closed() {
        let list = "emulator-5554 tcp:41295 localabstract:mobilecli-server\n\
                    emulator-5554 tcp:7813 localabstract:mobilecli-server\n\
                    emulator-5554 tcp:9000 tcp:9000\n\
                    emulator-5556 tcp:41296 localabstract:mobilecli-server\n";
        assert_eq!(other_ways(list, "emulator-5554", "tcp:7813"), ["tcp:41295"]);
    }
}
