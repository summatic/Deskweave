//! The parts of the Android SDK that the app uses: adb and the emulator.

use std::io::Read;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::herdr::find_program;
use crate::space::{Space, SpaceDirs};

/// The device has to have this name, so that no other device is ever touched.
pub const DEVICE: &str = "deskweave-kakao";
pub const KAKAO_TALK: &str = "com.kakao.talk";
/// Where this Mac reaches mobilecli's helper in the device. mobilecli itself takes a free port,
/// which agents could reach.
pub const HELPER_PORT: u16 = 7813;
/// The last pair that adb looks at, so that a device opened by Android Studio does not get it.
const CONSOLE_PORT: u16 = 5584;
pub const CONTROL_PORT: u16 = CONSOLE_PORT + GRPC;
const ADB_PORT: u16 = 5037;
/// The consoles and adb ports of all emulators, and what they add for gRPC.
const EMULATOR_PORTS: std::ops::RangeInclusive<u16> = 5554..=5585;
const GRPC: u16 = 3000;

/// Where emulators write down how to reach them.
const RUNNING: &str = "Library/Caches/TemporaryItems/avd/running";

const TIMEOUT: Duration = Duration::from_secs(20);
const POLL: Duration = Duration::from_millis(20);

/// With these a program could drive the device past the user's approval, or read the conversations
/// from its disk.
#[derive(Default)]
pub struct Closed {
    pub folders: Vec<PathBuf>,
    /// adb and the emulator write them on their first start.
    pub files: Vec<PathBuf>,
    pub ports: Vec<u16>,
}

/// Nothing until the device was made.
pub fn closed_to_agents(home: &Path) -> Closed {
    let disk = disk(home);
    if !disk.is_dir() {
        return Closed::default();
    }
    let grpc = EMULATOR_PORTS.map(|port| port + GRPC);
    let ports = [ADB_PORT, HELPER_PORT].into_iter();
    // The emulator also has a port for adb that is another one each time. It answers only to who has
    // the key.
    let files = [".android/adbkey", ".emulator_console_auth_token"];
    Closed {
        folders: vec![disk, home.join(".mobilecli"), home.join(RUNNING)],
        files: files.map(|file| home.join(file)).to_vec(),
        ports: ports.chain(EMULATOR_PORTS).chain(grpc).collect(),
    }
}

fn disk(home: &Path) -> PathBuf {
    home.join(format!(".android/avd/{DEVICE}.avd"))
}

/// How adb calls the device when the app started it.
pub fn own_serial() -> String {
    format!("emulator-{CONSOLE_PORT}")
}

#[derive(Clone)]
pub struct Sdk {
    home: PathBuf,
    pub folder: PathBuf,
}

impl Sdk {
    pub fn new(home: &Path) -> Self {
        let folder = std::env::var_os("ANDROID_HOME").map(PathBuf::from);
        Self {
            home: home.to_path_buf(),
            folder: folder.unwrap_or_else(|| home.join("Library/Android/sdk")),
        }
    }

    pub fn has_device(&self) -> bool {
        disk(&self.home).is_dir()
    }

    pub fn adb(&self, args: &[&str]) -> Result<String, String> {
        let mut command = self.adb_command()?;
        command.args(args);
        let (worked, text) = run(command, "adb")?;
        match worked {
            true => Ok(text),
            false => Err("가상 기기와 연결하지 못했습니다.".into()),
        }
    }

    fn adb_command(&self) -> Result<Command, String> {
        let own = self.folder.join("platform-tools/adb");
        let adb = Some(own)
            .filter(|adb| adb.is_file())
            .or_else(|| find_program("adb", &self.home))
            .ok_or("adb를 찾지 못했습니다. Android Studio를 먼저 설치해 주세요.")?;
        Ok(Command::new(adb))
    }

    /// How adb calls the device, if it is on.
    pub fn serial(&self) -> Result<Option<String>, String> {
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

    /// Starts the device without a window of its own. It goes on when the app crashes, and the next
    /// start of the app finds it.
    pub fn start(&self) -> Result<(), String> {
        let program = self.folder.join("emulator/emulator");
        let mut emulator = Command::new(&program)
            .args(["-avd", DEVICE, "-no-window", "-no-audio", "-gpu", "host"])
            .args(["-port", &CONSOLE_PORT.to_string()])
            .args(["-grpc", &CONTROL_PORT.to_string(), "-grpc-use-token"])
            // Its ports are other ones each time and take calls and texts without a key.
            .args(["-feature", "-ModemSimulator"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn()
            .map_err(|err| format!("{}를 실행하지 못했습니다: {err}", program.display()))?;
        thread::spawn(move || emulator.wait());
        Ok(())
    }

    /// After a start. What fails here can be done by hand on the screen.
    pub fn prepare(&self) {
        let serial = own_serial();
        // Its notice about handwriting swallows the first letter in a field.
        let settings = "settings put secure stylus_handwriting_enabled 0";
        let _ = self.adb(&["-s", &serial, "shell", settings]);
        // Without a saved state the device comes up on its home screen, where no chats can be read.
        let show = format!("monkey -p {KAKAO_TALK} -c android.intent.category.LAUNCHER 1");
        let _ = self.adb(&["-s", &serial, "shell", &show]);
    }

    /// Asks the device to save its state and end, and does not wait for it.
    pub fn stop(&self, serial: &str) -> Result<(), String> {
        let mut adb = self.adb_command()?;
        // Without the note the next start of the app would take this one for a device to go on with.
        let _ = self.note_ending();
        let mut stop = adb
            .args(["-s", serial, "emu", "kill"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn()
            .map_err(|err| format!("adb를 실행하지 못했습니다: {err}"))?;
        thread::spawn(move || stop.wait());
        Ok(())
    }

    /// Whether an emulator has the device's disk open, whoever started it.
    pub fn is_running(&self) -> bool {
        !self.processes().is_empty()
    }

    fn processes(&self) -> Vec<String> {
        let mut command = Command::new("/usr/bin/pgrep");
        command.args(["-f", &format!("qemu-system.*-avd {DEVICE}( |$)")]);
        let found = run(command, "pgrep").map(|(_, found)| found);
        found
            .unwrap_or_default()
            .lines()
            .map(str::to_string)
            .collect()
    }

    /// Whether the emulator that is running was asked to end, also by an app that is closed by now.
    /// It answers as usual until its state is saved.
    pub fn is_ending(&self) -> bool {
        let asked = std::fs::read_to_string(self.ending()).unwrap_or_default();
        let running = self.processes();
        asked.lines().any(|id| running.iter().any(|one| one == id))
    }

    fn note_ending(&self) -> std::io::Result<()> {
        let file = self.ending();
        std::fs::create_dir_all(file.parent().expect("the file is in a folder"))?;
        std::fs::write(file, self.processes().join("\n"))
    }

    fn ending(&self) -> PathBuf {
        let dirs = SpaceDirs::new(&self.home, Space::Personal);
        dirs.settings.join("device-ending")
    }

    /// What the device that the app started asks for with every call. The emulator writes it down for
    /// the user's own programs, and may leave the file behind.
    pub fn token(&self) -> Option<String> {
        let running = self.home.join("Library/Caches/TemporaryItems/avd/running");
        let files = std::fs::read_dir(running).ok()?.flatten();
        let tokens = files.filter_map(|file| {
            let text = std::fs::read_to_string(file.path()).ok()?;
            Some((file.metadata().ok()?.modified().ok()?, token_in(&text)?))
        });
        tokens.max().map(|(_, token)| token)
    }
}

/// The port for gRPC in the file is not always the one that was asked for, so it is not looked at.
fn token_in(running: &str) -> Option<String> {
    let value = |name: &str| {
        let mut lines = running.lines();
        let value = lines.find_map(|line| line.strip_prefix(name)?.strip_prefix('='));
        value.map(str::trim)
    };
    let ours = value("port.serial")? == CONSOLE_PORT.to_string() && value("avd.id")? == DEVICE;
    ours.then(|| value("grpc.token").map(str::to_string))?
}

/// Returns whether the program was content, and what it printed.
pub fn run(mut command: Command, name: &str) -> Result<(bool, String), String> {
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
    // adb and mobilecli leave a server running, which may keep the pipe open.
    let _ = end.recv_timeout(Duration::from_secs(1));
    let printed = String::from_utf8_lossy(&printed.lock().unwrap()).into_owned();
    Ok((status.success(), printed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_left_behind_does_not_hold_up_the_answer() {
        let mut command = Command::new("sh");
        command.args(["-c", "echo done; sleep 30 & exit 3"]);
        let started = Instant::now();
        assert_eq!(run(command, "sh").unwrap(), (false, "done\n".into()));
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn only_the_token_of_the_own_device_is_used() {
        let file = |name: &str, port: u16| {
            format!("port.serial={port}\navd.id={name}\ngrpc.port=8554\ngrpc.token=a=b\n")
        };
        assert_eq!(token_in(&file(DEVICE, 5584)), Some("a=b".into()));
        assert_eq!(token_in(&file("other", 5584)), None);
        assert_eq!(token_in(&file(DEVICE, 5554)), None);
    }
}
