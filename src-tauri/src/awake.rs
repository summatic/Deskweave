//! Keeps the Mac from falling asleep by itself. Closing the lid still puts it to sleep.

use std::process::{Child, Command, Stdio};

/// `caffeinate` runs while the Mac has to stay awake. It also ends with the app, however that ends.
#[derive(Default)]
pub struct Awake(Option<Child>);

impl Awake {
    pub fn keep(&mut self, awake: bool) {
        // One that ended by itself, or was stopped by the user, is started again.
        if let Some(Ok(Some(_))) = self.0.as_mut().map(Child::try_wait) {
            self.0 = None;
        }
        if awake && self.0.is_none() && cfg!(target_os = "macos") {
            self.0 = Command::new("/usr/bin/caffeinate")
                .args(["-i", "-w", &std::process::id().to_string()])
                .stdin(Stdio::null())
                .spawn()
                .inspect_err(|err| eprintln!("the Mac may fall asleep: {err}"))
                .ok();
        } else if !awake {
            if let Some(mut child) = self.0.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    /// What this process holds macOS awake with.
    fn is_held(pid: u32) -> bool {
        let output = Command::new("/usr/bin/pmset")
            .args(["-g", "assertions"])
            .output()
            .unwrap();
        String::from_utf8_lossy(&output.stdout).contains(&format!("pid {pid}(caffeinate)"))
    }

    #[test]
    fn the_mac_stays_awake_only_as_long_as_asked() {
        let mut awake = Awake::default();
        awake.keep(true);
        let pid = awake.0.as_ref().unwrap().id();
        let held = (0..50).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(100));
            is_held(pid)
        });
        assert!(held);
        awake.keep(false);
        assert!(!is_held(pid));
    }
}
