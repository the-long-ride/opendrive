//! Shared monochrome artwork for supported AI agents.

use super::icons::svg_icon_texture;
use eframe::egui::{Context, TextureHandle};

pub(crate) fn agent_icon(ctx: &Context, id: &str) -> Option<TextureHandle> {
    let svg: Option<&[u8]> = match id {
        "codex" => Some(include_bytes!("../../assets/agents/codex.svg")),
        "claude" => Some(include_bytes!("../../assets/agents/claudecode.svg")),
        "cursor" => Some(include_bytes!("../../assets/agents/cursor.svg")),
        "antigravity" => Some(include_bytes!("../../assets/agents/antigravity.svg")),
        "devin" => Some(include_bytes!("../../assets/agents/devin.svg")),
        "kiro" => Some(include_bytes!("../../assets/agents/kiro.svg")),
        "opencode" => Some(include_bytes!("../../assets/agents/opencode.svg")),
        "pi" => Some(include_bytes!("../../assets/agents/pi.svg")),
        "deepseek-harness" => Some(include_bytes!("../../assets/agents/deepseek.svg")),
        _ => None,
    };
    svg.map(|bytes| svg_icon_texture(ctx, id, bytes))
}
