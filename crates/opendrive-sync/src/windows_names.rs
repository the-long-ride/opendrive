//! Shared Windows names for filesystem replicas and Cloud Files placeholders.
use crate::NodeId;
use std::collections::HashSet;

fn is_windows_reserved_stem(upper: &str) -> bool {
    matches!(upper, "CON" | "PRN" | "AUX" | "NUL")
        || ((upper.starts_with("COM") || upper.starts_with("LPT"))
            && upper.len() == 4
            && upper.as_bytes()[3].is_ascii_digit()
            && upper.as_bytes()[3] != b'0')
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
