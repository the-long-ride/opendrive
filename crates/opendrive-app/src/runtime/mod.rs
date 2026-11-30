//! Headless runtime control plane: Bridge, vault backup, auth runners, mount orchestration, and app bootstrap.

pub mod agents;
pub mod app_logs;
pub mod auth_runner;
pub mod bridge;
pub mod bridge_types;
pub mod bridge_vault;
pub mod cli;
mod cli_commands;
mod cli_self_check;
pub mod explorer_batch;
pub mod explorer_collaboration;
mod explorer_favorites;
pub mod explorer_file_ops;
mod explorer_helpers;
pub mod explorer_inspector;
mod explorer_local;
mod explorer_open;
pub mod explorer_ops;
pub mod explorer_trash;
pub mod font_import;
pub mod font_url;
pub mod fonts;
pub(crate) mod image_decode;
pub mod log_mask;
pub mod mcp;
pub mod media_server;
pub mod mount_manager;
pub mod release_check;
pub mod ui;
#[cfg(windows)]
pub mod uninstall;
