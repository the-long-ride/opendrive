//! The Windows tempfile backend passes paths directly to Win32.
use std::ffi::{OsStr, OsString};
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Component, Path, PathBuf, Prefix};

const BACKSLASH: u16 = b'\\' as u16;
const SLASH: u16 = b'/' as u16;
const DOT: u16 = b'.' as u16;

fn filesystem_share(host: &OsStr, share: &OsStr) -> bool {
    !host.is_empty()
        && !share.is_empty()
        && !["pipe", "mailslot", "IPC$"]
            .iter()
            .any(|kind| share.eq_ignore_ascii_case(kind))
}

fn console_device_component(name: &OsStr) -> bool {
    name.eq_ignore_ascii_case("CONIN$") || name.eq_ignore_ascii_case("CONOUT$")
}

pub(super) fn extended_replica_path(path: &Path) -> io::Result<PathBuf> {
    let invalid = || io::Error::new(io::ErrorKind::InvalidInput, "invalid absolute replica path");
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return Err(invalid());
    };
    if !path.is_absolute() || path.file_name().is_none() {
        return Err(invalid());
    }
    let (introducer, drop) = match prefix.kind() {
        Prefix::Disk(_) => (r"\\?\", 0),
        Prefix::UNC(host, share) if filesystem_share(host, share) => (r"\\?\UNC\", 2),
        Prefix::VerbatimDisk(_) => ("", 0),
        Prefix::VerbatimUNC(host, share) if filesystem_share(host, share) => ("", 0),
        _ => return Err(invalid()),
    };
    let raw: Vec<u16> = path.as_os_str().encode_wide().collect();
    let prefix_len = prefix.as_os_str().encode_wide().count();
    let verbatim = introducer.is_empty();
    // Never switch CWD, follow a link, or give a previously normalized path
    // component literal meaning by adding the verbatim prefix.
    if raw.contains(&0)
        || raw[prefix_len..].contains(&(b':' as u16))
        || raw[prefix_len..]
            .split(|c| matches!(*c, BACKSLASH | SLASH))
            .any(|component| matches!(component, [DOT] | [DOT, DOT]))
        || (verbatim && raw.contains(&SLASH))
        || path
            .components()
            .any(|part| matches!(part, Component::Normal(name) if console_device_component(name)))
    {
        return Err(invalid());
    }
    if verbatim {
        return Ok(path.to_owned());
    }

    // Win32's lexical absolute path leaves links unresolved. Reject paths
    // whose ordinary parsing would change the path components or omit a name.
    let absolute = std::path::absolute(path)?;
    if absolute.components().ne(path.components())
        || absolute.components().any(|part| {
            let Component::Normal(name) = part else {
                return false;
            };
            let wide = name.encode_wide();
            wide.last().is_some_and(|c| c == b' ' as u16 || c == DOT)
                || name.encode_wide().any(|c| c < 32)
                || crate::windows_names::is_windows_reserved_stem(
                    &name
                        .to_string_lossy()
                        .split('.')
                        .next()
                        .unwrap_or_default()
                        .trim_end_matches(' ')
                        .to_ascii_uppercase(),
                )
        })
    {
        return Err(invalid());
    }
    let wide: Vec<u16> = introducer
        .encode_utf16()
        .chain(absolute.as_os_str().encode_wide().skip(drop).map(|c| {
            if c == SLASH {
                BACKSLASH
            } else {
                c
            }
        }))
        .collect();
    Ok(OsString::from_wide(&wide).into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extended_paths_preserve_only_supported_absolute_file_forms() {
        for (raw, expected) in [
            (r"C:\data\file", r"\\?\C:\data\file"),
            (r"C:/data/file", r"\\?\C:\data\file"),
            (
                r"\\example\share\data\file",
                r"\\?\UNC\example\share\data\file",
            ),
            (r"\\?\C:\data\file", r"\\?\C:\data\file"),
            (r"\\?\UNC\example\share\file", r"\\?\UNC\example\share\file"),
        ] {
            assert_eq!(
                extended_replica_path(Path::new(raw)).unwrap(),
                Path::new(expected)
            );
        }

        for raw in [
            "file",
            r"C:file",
            r"\rooted",
            r"C:\",
            r"\\.\C:\file",
            r"\\?\GLOBALROOT\Device\HarddiskVolume1\file",
            r"C:\data\.\file",
            r"C:\data\..\file",
            r"\\?\C:\data\..\file",
            r"C:\data\folder.\file",
            r"C:\data\file:alt",
            r"\\?\C:\data\file:alt",
            r"\\example\pipe\not-a-file",
            r"\\?\UNC\example\MAILSLOT\not-a-file",
            r"\\example\iPc$\not-a-file",
            r"\\?\UNC\example\IPC$\not-a-file",
            r"C:\data\cOnIn$",
            r"\\?\C:\data\CONOUT$",
            r"\\?\UNC\example\share\CoNoUt$\file",
            r"C:\data\LPT¹ .txt",
        ] {
            assert!(extended_replica_path(Path::new(raw)).is_err(), "{raw:?}");
        }
    }

    #[test]
    fn non_filesystem_namespace_checks_are_case_insensitive_and_exact() {
        let server = OsStr::new("example");
        for value in ["iPc$", "PIPE", "mAiLsLoT", ""] {
            assert!(!filesystem_share(server, OsStr::new(value)));
        }
        for value in ["data$", "ipc-backups", "pipe-data"] {
            assert!(filesystem_share(server, OsStr::new(value)));
        }
        for value in ["cOnIn$", "conOUT$"] {
            assert!(console_device_component(OsStr::new(value)));
        }
        for value in ["conin", "file-CONOUT$", "conin$backup"] {
            assert!(!console_device_component(OsStr::new(value)));
        }
    }

    #[test]
    fn extended_drive_and_share_paths_keep_full_leaf_and_parent() {
        let leaf = format!("{}.txt", "x".repeat(232));
        for base in [r"C:\work", r"\\example\share\work"] {
            let raw = Path::new(base).join("directory".repeat(5)).join(&leaf);
            let extended = extended_replica_path(&raw).unwrap();
            assert!(extended.as_os_str().encode_wide().count() > 260);
            assert_eq!(extended.file_name().unwrap(), leaf.as_str());
            assert!(extended.parent().unwrap().ends_with("directory".repeat(5)));
        }
    }
}
