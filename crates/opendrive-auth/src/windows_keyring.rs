//! Removes only OpenDrive-owned Windows generic credentials during full uninstall.

use crate::{keyring::SERVICE, AuthError, Result};
use std::io;
use std::ptr::null_mut;
use uuid::Uuid;
use windows_sys::Win32::Security::Credentials::{
    CredDeleteW, CredEnumerateW, CredFree, CREDENTIALW, CRED_TYPE_GENERIC,
};

const NOT_FOUND: i32 = 1168;

fn managed_target(target: &str) -> bool {
    let Some((target, service)) = target.rsplit_once('.') else {
        return false;
    };
    if service != SERVICE {
        return false;
    }
    let mut parts = target.split('/');
    let (Some(kind), Some(id), Some(secret), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    Uuid::parse_str(id).is_ok()
        && matches!(
            (kind, secret),
            ("acct", "refresh_token" | "service_account_json") | ("cred", "secret")
        )
}

fn remove_owned_target(
    credential_type: u32,
    name: &[u16],
    delete: impl FnOnce() -> io::Result<()>,
) -> Result<()> {
    if credential_type != CRED_TYPE_GENERIC
        || !String::from_utf16(name).is_ok_and(|target| managed_target(&target))
    {
        return Ok(());
    }
    match delete() {
        Ok(()) => Ok(()),
        Err(error) if error.raw_os_error() == Some(NOT_FOUND) => Ok(()),
        Err(error) => Err(AuthError::Keychain(error.to_string())),
    }
}

struct CredentialList(*mut *mut CREDENTIALW);

impl Drop for CredentialList {
    fn drop(&mut self) {
        // CredEnumerateW owns and releases the complete list as one allocation.
        unsafe { CredFree(self.0.cast()) };
    }
}

/// Removes OpenDrive credentials even when the local account configuration is missing.
pub fn remove_opendrive_credentials() -> Result<()> {
    let mut count = 0;
    let mut entries = null_mut();
    // The API returns count pointers in one allocation that remains valid until CredFree.
    if unsafe { CredEnumerateW(std::ptr::null(), 0, &mut count, &mut entries) } == 0 {
        let error = io::Error::last_os_error();
        return if error.raw_os_error() == Some(NOT_FOUND) {
            Ok(())
        } else {
            Err(AuthError::Keychain(error.to_string()))
        };
    }
    if entries.is_null() {
        return Ok(());
    }
    let list = CredentialList(entries);
    for &credential in unsafe { std::slice::from_raw_parts(list.0, count as usize) } {
        let Some(entry) = (unsafe { credential.as_ref() }) else {
            continue;
        };
        if entry.TargetName.is_null() {
            continue;
        }
        let mut len = 0;
        // Windows documents TargetName as a NUL-terminated UTF-16 string.
        while unsafe { *entry.TargetName.add(len) } != 0 {
            len += 1;
        }
        let target = unsafe { std::slice::from_raw_parts(entry.TargetName, len) };
        remove_owned_target(entry.Type, target, || {
            // TargetName is owned by the enumerated credential list until it is freed.
            if unsafe { CredDeleteW(entry.TargetName, CRED_TYPE_GENERIC, 0) } == 0 {
                Err(io::Error::last_os_error())
            } else {
                Ok(())
            }
        })?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credential_namespace_requires_exact_service_kind_and_uuid() {
        let id = Uuid::new_v4();
        for target in [
            format!("acct/{id}/refresh_token.opendrive"),
            format!("acct/{id}/service_account_json.opendrive"),
            format!("cred/{id}/secret.opendrive"),
        ] {
            assert!(managed_target(&target));
        }
        for target in [
            format!("acct/{id}/refresh_token.other"),
            format!("acct/{id}/secret.opendrive"),
            format!("prefix/acct/{id}/refresh_token.opendrive"),
            "acct/not-a-uuid/refresh_token.opendrive".into(),
        ] {
            assert!(!managed_target(&target));
        }
    }

    #[test]
    fn isolated_credential_store_removes_only_owned_generic_targets_and_allows_retry() {
        use std::collections::BTreeMap;
        let id = Uuid::new_v4();
        let owned = [
            format!("acct/{id}/refresh_token.opendrive"),
            format!("acct/{id}/service_account_json.opendrive"),
            format!("cred/{id}/secret.opendrive"),
        ];
        let unrelated = [
            format!("acct/{id}/refresh_token.another-app"),
            format!("cred/{id}/unrecognized.opendrive"),
            format!("acct/{id}/refresh_token.opendrive.example"),
        ];
        let mut fixture: BTreeMap<_, _> = owned
            .iter()
            .chain(&unrelated)
            .map(|target| (target.clone(), "test secret"))
            .collect();
        for target in owned.iter().chain(&unrelated) {
            remove_owned_target(
                CRED_TYPE_GENERIC,
                &target.encode_utf16().collect::<Vec<_>>(),
                || {
                    fixture.remove(target);
                    Ok(())
                },
            )
            .unwrap();
        }
        assert_eq!(fixture.into_keys().collect::<Vec<_>>(), {
            let mut expected = unrelated.to_vec();
            expected.sort();
            expected
        });
        let owned = owned[0].encode_utf16().collect::<Vec<_>>();
        remove_owned_target(2, &owned, || panic!("different credential type")).unwrap();
        remove_owned_target(CRED_TYPE_GENERIC, &[0xd800], || panic!("invalid UTF-16")).unwrap();
        remove_owned_target(CRED_TYPE_GENERIC, &owned, || {
            Err(io::Error::from_raw_os_error(NOT_FOUND))
        })
        .unwrap();
        assert!(remove_owned_target(CRED_TYPE_GENERIC, &owned, || Err(
            io::Error::from_raw_os_error(5)
        ))
        .is_err());
    }
}
