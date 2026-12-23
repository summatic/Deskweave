//! Tokens in the macOS keychain, stored separately for each space.
//!
//! Items are created through the keychain API, never with the `security` command. The keychain
//! lets the program that created an item read it without asking, so an item created by `security`
//! could be read from any terminal, including the other space's.

use crate::space::Space;

#[cfg(target_os = "macos")]
mod keychain {
    use super::*;
    use security_framework::base::Error;
    use security_framework::passwords::{
        delete_generic_password, get_generic_password, set_generic_password,
    };

    const NOT_FOUND: i32 = -25300; // errSecItemNotFound

    fn service(space: Space) -> String {
        format!("app.deskweave.{}", space.id())
    }

    fn message(err: Error) -> String {
        format!("키체인을 쓰지 못했습니다: {err}")
    }

    pub fn get(space: Space, name: &str) -> Result<Option<String>, String> {
        match get_generic_password(&service(space), name) {
            Ok(bytes) => String::from_utf8(bytes)
                .map(Some)
                .map_err(|_| "키체인에 저장된 값을 읽지 못했습니다.".to_string()),
            Err(err) if err.code() == NOT_FOUND => Ok(None),
            Err(err) => Err(message(err)),
        }
    }

    pub fn set(space: Space, name: &str, value: &str) -> Result<(), String> {
        set_generic_password(&service(space), name, value.as_bytes()).map_err(message)
    }

    pub fn delete(space: Space, name: &str) -> Result<(), String> {
        match delete_generic_password(&service(space), name) {
            Err(err) if err.code() != NOT_FOUND => Err(message(err)),
            _ => Ok(()),
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod keychain {
    use super::*;

    fn unsupported<T>() -> Result<T, String> {
        Err("토큰 저장은 macOS에서만 됩니다.".to_string())
    }

    pub fn get(_: Space, _: &str) -> Result<Option<String>, String> {
        unsupported()
    }

    pub fn set(_: Space, _: &str, _: &str) -> Result<(), String> {
        unsupported()
    }

    pub fn delete(_: Space, _: &str) -> Result<(), String> {
        unsupported()
    }
}

pub use keychain::{delete, get, set};
