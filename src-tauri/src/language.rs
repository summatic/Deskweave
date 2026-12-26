//! The language that the app speaks to the user. The code writes Korean, and what goes to the page
//! stays Korean until it is there (see src/core.ts). This is for what macOS shows, and for titles
//! that the app puts between the user's own.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::LazyLock;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    #[default]
    System,
    Ko,
    En,
}

/// Agents get some texts of the core too. Those have no English.
static CATALOG: LazyLock<HashMap<String, Option<String>>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../locale/core.en.json")).expect("the catalog is valid")
});
/// Korean until the app starts, for the tests.
static ENGLISH: AtomicBool = AtomicBool::new(false);

pub fn start(chosen: Language) {
    let english = match chosen {
        Language::System => !system_is_korean(),
        Language::Ko => false,
        Language::En => true,
    };
    ENGLISH.store(english, Ordering::Relaxed);
}

/// The page reads its language from its own address, see src/language.ts.
pub fn query() -> &'static str {
    match ENGLISH.load(Ordering::Relaxed) {
        true => "language=en",
        false => "language=ko",
    }
}

pub fn page() -> String {
    format!("index.html?{}", query())
}

/// `{0}` in the text stands for the first of the values.
pub fn say(korean: &str, values: &[&str]) -> String {
    let english = CATALOG.get(korean).and_then(Option::as_deref);
    match english.filter(|_| ENGLISH.load(Ordering::Relaxed)) {
        Some(english) => fill(english, values),
        None => fill(korean, values),
    }
}

/// In one pass, because a value can contain `{1}` itself.
fn fill(text: &str, values: &[&str]) -> String {
    let mut parts = text.split('{');
    let mut filled = parts.next().unwrap_or_default().to_string();
    for part in parts {
        let value = part
            .split_once('}')
            .and_then(|(at, rest)| Some((values.get(at.parse::<usize>().ok()?)?, rest)));
        match value {
            Some((value, rest)) => filled.extend([value, rest]),
            None => filled.extend(["{", part]),
        }
    }
    filled
}

/// The first of the languages in the Mac's settings. A Mac without an answer counts as Korean.
#[cfg(target_os = "macos")]
fn system_is_korean() -> bool {
    let answer = std::process::Command::new("/usr/bin/defaults")
        .args(["read", "-g", "AppleLanguages"])
        .output();
    answer.map_or(true, |answer| {
        first_is_korean(&String::from_utf8_lossy(&answer.stdout))
    })
}

#[cfg(not(target_os = "macos"))]
fn system_is_korean() -> bool {
    true
}

/// Reads `(\n    "ko-KR",\n    "en-US"\n)`, where a name without a dash has no quotes.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn first_is_korean(languages: &str) -> bool {
    let first = languages
        .split(['(', ')', ',', '"', '\n', ' '])
        .find(|part| !part.is_empty());
    first.is_none_or(|name| name == "ko" || name.starts_with("ko-"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_language_of_the_mac_counts() {
        assert!(first_is_korean("(\n    \"ko-KR\",\n    \"en-US\"\n)\n"));
        assert!(first_is_korean("(\n    ko\n)\n"));
        assert!(!first_is_korean("(\n    \"en-KR\",\n    \"ko-KR\"\n)\n"));
        assert!(!first_is_korean("(\n    en\n)\n"));
        assert!(first_is_korean(""));
    }

    #[test]
    fn values_are_put_in_once() {
        assert_eq!(fill("{0} 창 · {1}", &["{1}", "a{b"]), "{1} 창 · a{b");
        assert_eq!(fill("{x} {3}", &["a"]), "{x} {3}");
    }
}
