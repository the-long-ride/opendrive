//! Deletes the persistent OpenDrive values from the current Windows profile.

use anyhow::{Context, Result};
use std::io;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE,
};

const NAMES: &[&str] = &[
    "OPENDRIVE_CLIENT_ID",
    "OPENDRIVE_CLIENT_SECRET",
    "OPENDRIVE_MCP_TOKEN",
    "OPENDRIVE_DISABLE_WATCHDOG",
];

struct OpenKey(HKEY);

impl Drop for OpenKey {
    fn drop(&mut self) {
        // The successful open gives this wrapper ownership of the returned handle.
        unsafe { RegCloseKey(self.0) };
    }
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain([0]).collect()
}

pub(super) fn remove_current_user_values() -> Result<()> {
    delete_user_values(HKEY_CURRENT_USER, "Environment")
}

fn delete_user_values(root: HKEY, subkey: &str) -> Result<()> {
    if let Some(key) = open_key(root, subkey, KEY_SET_VALUE)? {
        remove_values(&key)?;
    }
    Ok(())
}

fn open_key(root: HKEY, subkey: &str, access: u32) -> Result<Option<OpenKey>> {
    let mut handle = null_mut();
    // The UTF-16 buffer and output pointer are valid for this synchronous call.
    let status = unsafe { RegOpenKeyExW(root, wide(subkey).as_ptr(), 0, access, &mut handle) };
    match status {
        ERROR_SUCCESS => Ok(Some(OpenKey(handle))),
        ERROR_FILE_NOT_FOUND => Ok(None),
        code => Err(io::Error::from_raw_os_error(code as i32))
            .context("Open current-user registry for OpenDrive environment cleanup"),
    }
}

fn remove_values(key: &OpenKey) -> Result<()> {
    for name in NAMES {
        // The key is still open and the NUL-terminated name lives through the call.
        match unsafe { RegDeleteValueW(key.0, wide(name).as_ptr()) } {
            ERROR_SUCCESS | ERROR_FILE_NOT_FOUND => {}
            code => {
                return Err(io::Error::from_raw_os_error(code as i32))
                    .with_context(|| format!("Remove user environment value {name}"))
            }
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "environment_tests.rs"]
mod tests;
