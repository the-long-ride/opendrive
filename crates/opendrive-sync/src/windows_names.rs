//! Shared Windows names for filesystem replicas and Cloud Files placeholders.
use crate::NodeId;
use std::collections::HashSet;

// Win32 also reserves the COM and LPT stems with superscript 1, 2, or 3.
pub(crate) fn is_windows_reserved_stem(upper: &str) -> bool {
    matches!(upper, "CON" | "PRN" | "AUX" | "NUL")
        || ((upper.starts_with("COM") || upper.starts_with("LPT"))
            && matches!(
                &upper[3..],
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            ))
}

pub fn sanitize_windows_entry_name(raw: &str) -> String {
    let replaced: String = raw
        .chars()
        .map(|c| {
            if matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = replaced.trim_end_matches(['.', ' ']);
    if trimmed.is_empty() {
        return "unnamed".to_string();
    }
    let stem = trimmed.split('.').next().unwrap_or(trimmed);
    if is_windows_reserved_stem(&stem.to_ascii_uppercase()) {
        format!("_{trimmed}")
    } else {
        trimmed.to_string()
    }
}

fn with_collision_suffix(base: &str, is_dir: bool, n: usize) -> String {
    if !is_dir {
        if let Some((stem, ext)) = base.rsplit_once('.') {
            if !stem.is_empty() && !ext.is_empty() {
                return format!("{stem} ({n}).{ext}");
            }
        }
    }
    format!("{base} ({n})")
}

pub fn deduplicate_windows_names(
    entries: Vec<(String, NodeId, bool, u64)>,
) -> Vec<(String, NodeId, bool, u64)> {
    let mut seen = HashSet::with_capacity(entries.len());
    let mut out = Vec::with_capacity(entries.len());
    for (raw_name, id, is_dir, size) in entries {
        let base = sanitize_windows_entry_name(&raw_name);
        let mut candidate = base.clone();
        let mut n = 2usize;
        while !seen.insert(candidate.to_ascii_lowercase()) {
            candidate = with_collision_suffix(&base, is_dir, n);
            n += 1;
        }
        out.push((candidate, id, is_dir, size));
    }
    out
}

pub(crate) fn project(nodes: &[opendrive_store::Node]) -> std::collections::HashMap<i64, String> {
    deduplicate_windows_names(
        nodes
            .iter()
            .map(|n| {
                (
                    n.effective_name().to_owned(),
                    n.id as NodeId,
                    n.is_folder(),
                    0,
                )
            })
            .collect(),
    )
    .into_iter()
    .map(|(name, id, ..)| (id as i64, name))
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{SyncEngine, VfsEngine};
    use opendrive_store::Store;
    use uuid::Uuid;

    #[test]
    fn windows_device_suffixes_are_escaped_without_changing_ordinary_names() {
        for prefix in ["COM", "lPt"] {
            for digit in '1'..='9' {
                let raw = format!("{prefix}{digit}.txt");
                assert_eq!(sanitize_windows_entry_name(&raw), format!("_{raw}"));
            }
            for digit in ['¹', '²', '³'] {
                for extension in ["", ".txt", ".tar.gz"] {
                    let raw = format!("{prefix}{digit}{extension}");
                    assert_eq!(sanitize_windows_entry_name(&raw), format!("_{raw}"));
                }
            }
        }
        for ordinary in ["COM0", "LPT10", "COM⁴.txt", "COM¹0.txt", "xCOM¹.txt"] {
            assert_eq!(sanitize_windows_entry_name(ordinary), ordinary);
        }
        let long = format!("{}.txt", "x".repeat(251));
        assert_eq!(sanitize_windows_entry_name(&long), long);
    }

    #[tokio::test]
    async fn projection_matches_placeholder_names_for_missing_labels_and_collisions() {
        let engine = SyncEngine::new(Store::open_in_memory().unwrap());
        let root = engine.seed_root_account(Uuid::new_v4(), "Drive").unwrap();
        let mut file = engine.get_node(root).unwrap().unwrap();
        file.kind = "file".into();
        file.parent_id = Some(root as i64);
        let cases = [
            ("", "", "", "unnamed"),
            ("COM¹.txt", "", "COM¹.txt", "_COM¹.txt"),
            ("CON.txt", "", "CON.txt", "_CON.txt"),
            ("LPT².log", "", "LPT².log", "_LPT².log"),
            ("a?.txt", "", "a?.txt", "a_.txt"),
            ("b", "A_.txt", "A_.txt", "A_ (2).txt"),
            ("unbacked.txt", "", "unbacked.txt", "unbacked.txt"),
            ("z", "cOm³.txt", "cOm³.txt", "_cOm³.txt"),
        ];
        for (name, label, ..) in cases {
            let store = engine.store().lock();
            file.id = store.reserve_node_id().unwrap();
            file.drive_id = format!("id-{}", file.id);
            file.name = name.into();
            file.display_name = label.into();
            store.upsert_node(&file).unwrap();
        }

        let children = engine.store().lock().list_children(root as i64).unwrap();
        let paths = project(&children);
        let entries = engine.list(root, None).await.unwrap().entries;
        assert_eq!(entries.len(), cases.len());
        for (entry, (_, _, raw, _)) in entries.iter().zip(cases) {
            assert_eq!(entry.name, raw);
        }
        let placeholders = deduplicate_windows_names(
            entries
                .into_iter()
                .map(|n| (n.name, n.id, false, n.size))
                .collect(),
        );
        for ((name, id, ..), (_, _, _, expected)) in placeholders.into_iter().zip(cases) {
            assert_eq!(name, expected);
            assert_eq!(paths[&(id as i64)], expected);
            #[cfg(windows)]
            assert_eq!(
                engine.node_rel_path(root, id).unwrap(),
                std::path::Path::new(expected)
            );
        }
    }
}
