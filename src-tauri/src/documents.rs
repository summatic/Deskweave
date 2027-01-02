//! Reads the files that the second brain and Artifacts panes show.
//!
//! The app itself runs outside the space's sandbox, but agents can write to these folders. A link
//! planted there must not make the app read the other space on an agent's behalf, so nothing here
//! follows symlinks.

use std::ffi::CString;
use std::fs::{self, File};
use std::io::{self, Read};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};
use tauri::http::{Response, StatusCode};

use crate::space::SpaceDirs;

pub(crate) const MAX_FILE_BYTES: u64 = 20 * 1024 * 1024;
const MAX_ENTRIES: usize = 5000;

/// Agent-made pages run their own scripts, but in an origin of their own and without the network.
const PAGE_POLICY: &str = "sandbox allow-scripts; default-src 'none'; \
    script-src 'unsafe-inline' 'unsafe-eval' artifact: blob:; style-src 'unsafe-inline' artifact:; \
    img-src artifact: data: blob:; font-src artifact: data:; media-src artifact: data: blob:; \
    worker-src blob:; form-action 'none'; base-uri 'none'";

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Brain,
    Artifacts,
    /// What the user attached in the chat.
    Attachments,
}

impl Source {
    fn root(self, dirs: &SpaceDirs) -> &Path {
        match self {
            Source::Brain => &dirs.brain,
            Source::Artifacts => &dirs.artifacts,
            Source::Attachments => &dirs.attachments,
        }
    }

    fn lists(self, path: &Path) -> bool {
        let extension = path.extension().and_then(|extension| extension.to_str());
        match extension.map(str::to_ascii_lowercase).as_deref() {
            Some("md" | "markdown") => true,
            Some("html" | "htm") => matches!(self, Source::Artifacts),
            _ => false,
        }
    }
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Entry {
    /// Relative to the source's folder, with `/` between the parts.
    pub path: String,
    pub modified_ms: u64,
}

#[derive(Debug, Serialize)]
pub struct Listing {
    /// The folder that is listed.
    pub root: PathBuf,
    /// Every folder below it, also those without documents, written like the path of an entry.
    pub folders: Vec<String>,
    pub entries: Vec<Entry>,
    /// The folder holds more files or folders than the pane lists.
    pub truncated: bool,
}

pub fn list(dirs: &SpaceDirs, source: Source) -> io::Result<Listing> {
    let root = source.root(dirs);
    let mut listing = Listing {
        root: root.to_path_buf(),
        folders: Vec::new(),
        entries: Vec::new(),
        truncated: false,
    };
    match fs::symlink_metadata(root) {
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            if matches!(source, Source::Brain) && dirs.has_chosen_brain() {
                return Err(io::Error::other(
                    "고른 폴더가 없어졌거나 옮겨졌습니다. 환경설정의 Second brain에서 다시 골라 주세요.",
                ));
            }
            return Ok(listing);
        }
        Err(err) => return Err(err),
        Ok(metadata) if !metadata.is_dir() => {
            return Err(io::Error::other(
                "폴더가 아니거나 다른 곳을 가리키는 링크입니다.",
            ))
        }
        Ok(_) => {}
    }
    let mut folders = vec![root.to_path_buf()];
    while let Some(folder) = folders.pop() {
        // Agents change these folders while they are listed, so files may vanish in between.
        let Ok(children) = fs::read_dir(&folder) else {
            continue;
        };
        for child in children.flatten() {
            let (path, Ok(kind)) = (child.path(), child.file_type()) else {
                continue;
            };
            let Some(relative) = path.strip_prefix(root).ok().and_then(Path::to_str) else {
                continue;
            };
            if is_hidden(&path) {
                continue;
            }
            if kind.is_dir() {
                if listing.folders.len() == MAX_ENTRIES {
                    listing.truncated = true;
                } else {
                    listing.folders.push(relative.to_string());
                }
                folders.push(path);
            } else if kind.is_file() && source.lists(&path) {
                if listing.entries.len() == MAX_ENTRIES {
                    listing.truncated = true;
                    return Ok(listing);
                }
                listing.entries.push(Entry {
                    path: relative.to_string(),
                    modified_ms: modified_ms(&child),
                });
            }
        }
    }
    Ok(listing)
}

fn is_hidden(path: &Path) -> bool {
    path.file_name()
        .is_none_or(|name| name.as_bytes().starts_with(b".") || name == "node_modules")
}

fn modified_ms(child: &fs::DirEntry) -> u64 {
    child
        .metadata()
        .and_then(|metadata| metadata.modified())
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |age| age.as_millis() as u64)
}

pub fn read(dirs: &SpaceDirs, source: Source, path: &str) -> io::Result<Vec<u8>> {
    let relative = Path::new(path);
    let plain = |part: Component| matches!(part, Component::Normal(_));
    if !relative.components().all(plain)
        || relative
            .ancestors()
            .any(|part| !part.as_os_str().is_empty() && is_hidden(part))
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let root = source.root(dirs);
    // Agents can put a link anywhere in the space. A folder that the user chose lies outside it.
    let base = if root.starts_with(&dirs.root) {
        &dirs.root
    } else {
        root
    };
    let file = open_without_links(base, &root.join(relative))?;
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut bytes = Vec::new();
    file.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    Ok(bytes)
}

/// Opens `path` one part at a time below `base`, and fails if any part, `base` included, is a link.
/// Checking the path first and opening it afterwards would leave time to swap a folder for a link.
fn open_without_links(base: &Path, path: &Path) -> io::Result<File> {
    let relative: PathBuf = path.strip_prefix(base).map_err(io::Error::other)?.into();
    let mut file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY)
        .open(base)?;
    for part in relative.components() {
        let name = CString::new(part.as_os_str().as_bytes())?;
        // O_NONBLOCK: opening a named pipe would otherwise wait for a writer forever.
        let flags = libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK;
        // SAFETY: `file` is open and `name` is a valid C string for the whole call.
        let descriptor = unsafe { libc::openat(file.as_raw_fd(), name.as_ptr(), flags) };
        if descriptor < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: openat just returned this descriptor, and nothing else owns it.
        file = unsafe { File::from_raw_fd(descriptor) };
    }
    Ok(file)
}

/// Answers `brain://localhost/<path>`, and the same under `artifact` and `attached`.
pub fn respond(dirs: &SpaceDirs, source: Source, url_path: &str) -> Response<Vec<u8>> {
    let path = percent_encoding::percent_decode_str(url_path.trim_start_matches('/'));
    let body = path
        .decode_utf8()
        .map_err(io::Error::other)
        .and_then(|path| read(dirs, source, &path));
    let (status, mime, body) = match body {
        Ok(body) => (StatusCode::OK, mime_of(url_path), body),
        Err(err) => (
            StatusCode::NOT_FOUND,
            "text/plain; charset=utf-8",
            format!("파일을 열 수 없습니다: {err}").into_bytes(),
        ),
    };
    Response::builder()
        .status(status)
        .header("Content-Type", mime)
        .header("X-Content-Type-Options", "nosniff")
        .header("Content-Security-Policy", PAGE_POLICY)
        .header("Cache-Control", "no-store")
        .body(body)
        .expect("the headers are constants")
}

fn mime_of(path: &str) -> &'static str {
    let extension = path.rsplit('.').next().unwrap_or_default();
    match extension.to_ascii_lowercase().as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "mp3" => "audio/mpeg",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        _ => "application/octet-stream",
    }
}
