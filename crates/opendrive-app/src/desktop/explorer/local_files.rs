//! Background refresh and display of local files for the currently visible folder.

use super::jobs::ExplorerJobEvent;
use crate::design::widgets::{pill_button, ButtonVariant, IconKind};
use crate::design::{formatters::format_bytes, theme::ThemePalette};
use crate::desktop::{ControlCenterApp, UiAction};
use eframe::egui::{self, RichText};
use opendrive_sync::{LocalFile, NodeId};
use std::time::{Duration, Instant};
use uuid::Uuid;

type Folder = (Uuid, NodeId);
const SCAN_INTERVAL: Duration = Duration::from_secs(1);

#[derive(Debug, Clone, Default)]
pub(crate) struct LocalFolderScan {
    pending: bool,
    last_scan: Option<(Folder, Instant)>,
    results: Option<(Folder, Vec<LocalFile>)>,
}

impl LocalFolderScan {
    fn reset(&mut self) {
        self.results = None;
        self.last_scan = None;
    }

    fn try_begin(&mut self, key: Folder, now: Instant) -> bool {
        if self.pending
            || self
                .last_scan
                .is_some_and(|(previous, at)| previous == key && now - at < SCAN_INTERVAL)
        {
            return false;
        }
        self.pending = true;
        self.last_scan = Some((key, now));
        true
    }

    pub(super) fn files_for(&self, folder: Option<Folder>) -> &[LocalFile] {
        self.results
            .as_ref()
            .filter(|(key, _)| Some(*key) == folder)
            .map_or(&[], |(_, files)| files)
    }

    pub(crate) fn complete(&mut self, key: Folder, files: Vec<LocalFile>) {
        self.pending = false;
        self.results = Some((key, files));
    }
}

impl ControlCenterApp {
    pub(crate) fn poll_local_folder(&mut self, ctx: &egui::Context) {
        if !self.explorer.open || self.terminal_open {
            return;
        }
        let Some(key @ (account_id, folder_id)) = self.explorer.active_account_and_folder() else {
            return;
        };
        ctx.request_repaint_after(SCAN_INTERVAL);
        let scan = &mut self.explorer.local_files;
        if !self.bridge.mounts().is_account_mounted(account_id) {
            scan.reset();
            return;
        }
        if !scan.try_begin(key, Instant::now()) {
            return;
        }
        let bridge = self.bridge.clone();
        let tx = self.explorer_tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let files = bridge
                .explorer_unindexed_files(account_id, folder_id)
                .unwrap_or_default();
            let _ = tx.send(ExplorerJobEvent::LocalFiles { key, files });
            ctx.request_repaint();
        });
    }

    pub(crate) fn upload_local_file(&mut self, name: String) {
        let Some((account_id, folder_id)) = self.explorer.active_account_and_folder() else {
            return;
        };
        if self.explorer.is_busy(account_id) {
            return;
        }
        self.spawn_explorer_job(account_id, move |bridge| {
            let file = bridge
                .explorer_unindexed_files(account_id, folder_id)
                .and_then(|files| files.into_iter().find(|file| file.name == name))
                .ok_or_else(|| format!("Local file is no longer available to upload: {name}"))?;
            let summary = bridge.explorer_sync_up(account_id, folder_id, &[file.path])?;
            Ok(ExplorerJobEvent::Mutated {
                account_id,
                folder_id: Some(folder_id),
                message: format!("Uploaded {} file(s)", summary.uploaded_files),
            })
        });
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum LocalFileVisibility {
    Empty,
    Filtered,
    Visible,
}

pub(super) fn render_local_files(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    files: &[LocalFile],
    search: &str,
    upload_enabled: bool,
    actions: &mut Vec<UiAction>,
) -> LocalFileVisibility {
    if files.is_empty() {
        return LocalFileVisibility::Empty;
    }
    let query = search.trim().to_lowercase();
    let mut matching = files
        .iter()
        .filter(|file| file.name.to_lowercase().contains(&query))
        .peekable();
    if matching.peek().is_none() {
        return LocalFileVisibility::Filtered;
    }
    ui.label(
        RichText::new(crate::design::i18n::tr(ui, "On this device"))
            .strong()
            .color(pal.text_primary),
    );
    egui::ScrollArea::vertical()
        .id_salt("explorer_local_files")
        .max_height(120.0)
        .show(ui, |ui| {
            for file in matching {
                ui.horizontal(|ui| {
                    let upload = crate::design::i18n::tr(ui, "Upload to Drive");
                    if pill_button(
                        ui,
                        pal,
                        Some(IconKind::CloudUpload),
                        upload,
                        ButtonVariant::Default,
                        true,
                        upload_enabled,
                    ) {
                        actions.push(UiAction::ExplorerUploadLocalFile(file.name.clone()));
                    }
                    ui.label(
                        RichText::new(format_bytes(file.size))
                            .monospace()
                            .color(pal.text_muted),
                    );
                    ui.add(egui::Label::new(&file.name).truncate())
                        .on_hover_text(&file.name);
                });
            }
        });
    ui.add_space(6.0);
    LocalFileVisibility::Visible
}
