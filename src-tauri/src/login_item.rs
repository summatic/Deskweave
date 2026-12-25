//! Opens the app when the user signs in to the Mac.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use tauri::{Manager, WebviewWindow};

const LABEL: &str = "app.deskweave.login";

fn file(home: &Path) -> PathBuf {
    home.join("Library/LaunchAgents")
        .join(format!("{LABEL}.plist"))
}

/// The installed app that this program is part of. None for one started from the source.
fn bundle(program: &Path) -> Option<&Path> {
    program
        .ancestors()
        .find(|path| path.extension().is_some_and(|it| it == "app"))
}

fn definition(app: &Path) -> String {
    let app = app.display().to_string();
    let app = app
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>{LABEL}</string>
  <key>ProgramArguments</key>
  <array>
    <string>/usr/bin/open</string>
    <string>{app}</string>
  </array>
  <key>RunAtLoad</key>
  <true/>
</dict>
</plist>
"#
    )
}

fn set(home: &Path, app: Option<&Path>) -> io::Result<()> {
    let file = file(home);
    match app {
        Some(app) => {
            fs::create_dir_all(file.parent().expect("the file is in a folder"))?;
            fs::write(&file, definition(app))
        }
        None => match fs::remove_file(&file) {
            Err(err) if err.kind() != io::ErrorKind::NotFound => Err(err),
            _ => Ok(()),
        },
    }
}

fn home_of(window: &WebviewWindow) -> Result<PathBuf, String> {
    window.path().home_dir().map_err(|err| err.to_string())
}

#[tauri::command(async)]
pub fn login_item(window: WebviewWindow) -> Result<bool, String> {
    Ok(file(&home_of(&window)?).exists())
}

/// macOS reads the file at the next sign-in.
#[tauri::command(async)]
pub fn set_login_item(window: WebviewWindow, on: bool) -> Result<(), String> {
    let program = std::env::current_exe().map_err(|err| err.to_string())?;
    let app = on.then(|| bundle(&program));
    if app == Some(None) {
        return Err("설치한 앱에서만 켤 수 있습니다.".into());
    }
    set(&home_of(&window)?, app.flatten()).map_err(|err| format!("저장하지 못했습니다: {err}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_installed_app_can_open_at_sign_in() {
        let app = Path::new("/Applications/A & B.app");
        assert_eq!(bundle(&app.join("Contents/MacOS/deskweave")), Some(app));
        assert_eq!(bundle(Path::new("/src/target/debug/deskweave")), None);

        let home = std::env::temp_dir().join(format!("dw-login-item-{}", std::process::id()));
        set(&home, Some(app)).unwrap();
        let text = fs::read_to_string(file(&home)).unwrap();
        assert!(text.contains("<string>/Applications/A &amp; B.app</string>"));
        #[cfg(target_os = "macos")]
        assert!(std::process::Command::new("/usr/bin/plutil")
            .arg("-lint")
            .arg(file(&home))
            .status()
            .unwrap()
            .success());
        set(&home, None).unwrap();
        set(&home, None).unwrap();
        assert!(!file(&home).exists());
        fs::remove_dir_all(&home).unwrap();
    }
}
