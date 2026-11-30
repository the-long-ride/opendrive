//! Reads and updates the same Windows sign-in registration as the NSIS installer.

use std::{io, os::windows::ffi::OsStrExt, path::Path, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS},
    System::Registry::{
        RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_DWORD, REG_SZ,
        RRF_RT_REG_SZ,
    },
};

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE_NAME: &str = "OpenDrive";
const INSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\OpenDrive";
const STARTUP_PREFERENCE: &str = "StartAtSignIn";

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn command(exe: &Path) -> Vec<u16> {
    std::iter::once(u16::from(b'"'))
        .chain(exe.as_os_str().encode_wide())
        .chain([u16::from(b'"'), 0])
        .collect()
}

pub(crate) fn enabled() -> io::Result<bool> {
    is_registered(RUN_KEY, &std::env::current_exe()?)
}

pub(crate) fn set_enabled(enabled: bool) -> io::Result<()> {
    set_install_startup(RUN_KEY, INSTALL_KEY, &std::env::current_exe()?, enabled)
}

fn set_install_startup(
    run_key: &str,
    install_key: &str,
    exe: &Path,
    enabled: bool,
) -> io::Result<()> {
    let install_dir = read_string(install_key, "InstallLocation")?;
    let is_installed = exe
        .parent()
        .zip(install_dir.as_deref())
        .is_some_and(|(parent, path)| {
            parent.to_string_lossy().to_lowercase() == path.to_lowercase()
        });
    let previous = is_registered(run_key, exe)?;
    update_registration(run_key, exe, enabled)?;
    if is_installed {
        let value = u32::from(enabled);
        // Setup reads this DWORD to distinguish an explicit opt-out from a missing Run entry.
        let result = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                wide(install_key).as_ptr(),
                wide(STARTUP_PREFERENCE).as_ptr(),
                REG_DWORD,
                (&raw const value).cast(),
                size_of::<u32>() as u32,
            )
        };
        if result != ERROR_SUCCESS {
            update_registration(run_key, exe, previous)?;
            return Err(io::Error::from_raw_os_error(result as i32));
        }
    }
    Ok(())
}

fn is_registered(key: &str, exe: &Path) -> io::Result<bool> {
    let expected = command(exe);
    let expected = String::from_utf16_lossy(&expected[..expected.len() - 1]);
    Ok(read_string(key, VALUE_NAME)?
        .is_some_and(|value| value.to_lowercase() == expected.to_lowercase()))
}

fn read_string(key: &str, name: &str) -> io::Result<Option<String>> {
    let mut value = vec![0u16; 32768];
    let mut bytes = (value.len() * size_of::<u16>()) as u32;
    // Registry reads are synchronous and all buffers remain valid through the call.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide(key).as_ptr(),
            wide(name).as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            value.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    match status {
        ERROR_SUCCESS => {
            value.truncate(bytes as usize / size_of::<u16>());
            Ok(Some(String::from_utf16_lossy(
                &value[..value.len().saturating_sub(1)],
            )))
        }
        ERROR_FILE_NOT_FOUND => Ok(None),
        code => Err(io::Error::from_raw_os_error(code as i32)),
    }
}

fn update_registration(key: &str, exe: &Path, enabled: bool) -> io::Result<()> {
    let subkey = wide(key);
    let name = wide(VALUE_NAME);
    let status = if enabled {
        let value = command(exe);
        // The Run value stores the quoted executable path as a NUL-terminated REG_SZ.
        unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                subkey.as_ptr(),
                name.as_ptr(),
                REG_SZ,
                value.as_ptr().cast(),
                (value.len() * size_of::<u16>()) as u32,
            )
        }
    } else if is_registered(key, exe)? {
        // Leave a registration pointing to another executable alone.
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, subkey.as_ptr(), name.as_ptr()) }
    } else {
        return Ok(());
    };
    match status {
        ERROR_SUCCESS | ERROR_FILE_NOT_FOUND if !enabled => Ok(()),
        ERROR_SUCCESS => Ok(()),
        code => Err(io::Error::from_raw_os_error(code as i32)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::Registry::{RegDeleteKeyW, RRF_RT_REG_DWORD};

    struct TestKey(String);

    impl Drop for TestKey {
        fn drop(&mut self) {
            // This test owns the random subkey and creates no nested keys.
            unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, wide(&self.0).as_ptr()) };
        }
    }

    #[test]
    fn startup_registration_round_trips_and_preserves_another_installation() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let key = TestKey(format!(
            r"Software\OpenDriveStartupTest-{}-{nonce}",
            std::process::id()
        ));
        let app = Path::new(r"C:\Example Folder\OpenDrive\opendrive.exe");
        let other = Path::new(r"D:\Other\opendrive.exe");
        assert!(!is_registered(&key.0, app).unwrap());
        update_registration(&key.0, app, true).unwrap();
        assert!(is_registered(&key.0, app).unwrap());
        assert!(!is_registered(&key.0, other).unwrap());
        update_registration(&key.0, other, false).unwrap();
        assert!(is_registered(&key.0, app).unwrap());
        update_registration(&key.0, app, false).unwrap();
        assert!(!is_registered(&key.0, app).unwrap());
        update_registration(&key.0, app, false).unwrap();
    }

    #[test]
    fn installed_startup_preference_tracks_explicit_choices() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let run = TestKey(format!(
            r"Software\OpenDriveTestRun-{}-{nonce}",
            std::process::id()
        ));
        let install = TestKey(format!(
            r"Software\OpenDriveTestInstall-{}-{nonce}",
            std::process::id()
        ));
        let exe = Path::new(r"C:\Example Folder\OpenDrive\opendrive.exe");
        let dir = wide(r"C:\Example Folder\OpenDrive");
        assert_eq!(
            unsafe {
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    wide(&install.0).as_ptr(),
                    wide("InstallLocation").as_ptr(),
                    REG_SZ,
                    dir.as_ptr().cast(),
                    (dir.len() * size_of::<u16>()) as u32,
                )
            },
            ERROR_SUCCESS
        );
        for (target, choice, expected) in [
            (exe, true, 1),
            (exe, false, 0),
            (Path::new(r"D:\Portable\opendrive.exe"), true, 0),
        ] {
            set_install_startup(&run.0, &install.0, target, choice).unwrap();
            assert_eq!(is_registered(&run.0, target).unwrap(), choice);
            let mut value = u32::MAX;
            let mut bytes = size_of::<u32>() as u32;
            assert_eq!(
                unsafe {
                    RegGetValueW(
                        HKEY_CURRENT_USER,
                        wide(&install.0).as_ptr(),
                        wide(STARTUP_PREFERENCE).as_ptr(),
                        RRF_RT_REG_DWORD,
                        null_mut(),
                        (&raw mut value).cast(),
                        &mut bytes,
                    )
                },
                ERROR_SUCCESS
            );
            assert_eq!(value, expected);
        }
    }
}
