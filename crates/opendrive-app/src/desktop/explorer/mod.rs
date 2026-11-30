//! Full-viewport Google Drive-inspired Cloud Explorer split layout and per-account session state.

mod account_navigation;
mod cache;
pub mod collaboration;
mod collaboration_results;
mod collaboration_ui;
mod confirm_delete_ui;
mod favorite_editor;
pub mod favorites;
mod favorites_ui;
mod favorites_view;
pub mod file_ops_modal;
pub mod file_ops_ui;
pub(crate) mod inspector;
mod inspector_layout;
mod inspector_ui;
mod item_visuals;
pub mod items;
mod items_grid;
pub mod jobs;
pub mod list_header;
pub(crate) mod local_files;
mod main_pane;
pub(crate) mod navigation;
mod scope_list;
mod scope_nav;
mod scope_selection;
pub mod selection;
pub mod sidebar;
pub mod toolbar;
mod toolbar_actions;
pub mod trash;
mod trash_confirmation;
mod trash_mutation;
mod trash_ui;

pub(crate) use self::file_ops_modal::{handle_explorer_file_op_action, render_explorer_modal};
pub use self::file_ops_modal::{ExplorerClipboard, ExplorerModal};
use self::item_visuals::{item_frame, media_icon_and_color, paint_entry_icon};
pub use self::list_header::ExplorerSortColumn;
use self::main_pane::render_main_pane;
pub use self::navigation::ExplorerNavigation;
use self::sidebar::render_explorer_sidebar;
use crate::design::theme::ThemePalette;
use crate::design::widgets::IconKind;
use crate::desktop::{ControlCenterApp, UiAction};
use crate::runtime::explorer_ops::ExplorerEntry;
use eframe::egui::{self, Align, Color32, Frame, Layout, Margin, Stroke, Vec2};
use opendrive_sync::NodeId;
use std::collections::HashMap;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExplorerScope {
    #[default]
    MyDrive,
    SharedWithMe,
    Favorites,
    Trash,
}

impl ExplorerScope {
    const ALL: [Self; 4] = [
        Self::MyDrive,
        Self::SharedWithMe,
        Self::Favorites,
        Self::Trash,
    ];

    fn icon(self) -> IconKind {
        match self {
            Self::MyDrive => IconKind::Folder,
            Self::SharedWithMe => IconKind::Cloud,
            Self::Favorites => IconKind::Star,
            Self::Trash => IconKind::Trash,
        }
    }

    pub(super) fn is_virtual(self) -> bool {
        matches!(self, Self::Favorites | Self::Trash)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::MyDrive => "My Drive",
            Self::SharedWithMe => "Shared with me",
            Self::Favorites => "Favorites",
            Self::Trash => "Trash",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExplorerViewMode {
    #[default]
    List,
    Grid,
}

#[derive(Debug, Clone, Default)]
pub struct AccountExplorerSession {
    pub scope: ExplorerScope,
    pub breadcrumbs: Vec<(NodeId, String)>,
    pub entries: Vec<ExplorerEntry>,
    pub folder_cache: HashMap<NodeId, Vec<ExplorerEntry>>,
    pub cache_epoch: u64,
    pub selected_id: Option<NodeId>,
    pub anchor_id: Option<NodeId>,
    pub selected_ids: Vec<NodeId>,
    pub search_query: String,
    pub sort_col: ExplorerSortColumn,
    pub sort_desc: bool,
    pub loaded: bool,
}

#[derive(Debug, Clone, Default)]
pub struct ExplorerState {
    inspector: inspector::InspectorState,
    navigation: HashMap<Uuid, navigation::History>,
    pub(crate) favorite_open_request: Option<Uuid>,
    favorites: HashMap<Uuid, favorites_view::FavoritesView>,
    trash: HashMap<Uuid, trash::TrashView>,
    pub open: bool,
    pub active_account_id: Option<Uuid>,
    pub view_mode: ExplorerViewMode,
    pub sessions: HashMap<Uuid, AccountExplorerSession>,
    pub busy_accounts: HashMap<Uuid, usize>,
    pub clipboard: Option<ExplorerClipboard>,
    pub modal: Option<ExplorerModal>,
    collaboration_link_request: Option<Uuid>,
    pub(crate) local_files: local_files::LocalFolderScan,
    pending_lists: HashMap<(Uuid, Option<NodeId>), usize>,
    pub(crate) last_item_click: Option<(Uuid, NodeId, egui::Pos2, f64)>,
}

fn render_bento_pane(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    card_rect: egui::Rect,
    shadow_color: Color32,
    pad: f32,
    add_body: impl FnOnce(&mut egui::Ui),
) {
    let radius = egui::CornerRadius::same(12);
    let p = ui.painter();
    p.rect_filled(
        card_rect.translate(Vec2::new(3.5, 3.5)),
        radius,
        shadow_color,
    );
    p.rect(
        card_rect,
        radius,
        pal.card_bg,
        Stroke::new(1.5, pal.tactile_ink),
        egui::StrokeKind::Inside,
    );
    let inner = card_rect.shrink(pad);
    let builder = egui::UiBuilder::new()
        .max_rect(inner)
        .layout(Layout::top_down(Align::Min));
    let mut child = ui.new_child(builder);
    child.set_clip_rect(inner);
    add_body(&mut child);
}

pub fn render_explorer_panel(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    app: &mut ControlCenterApp,
    actions: &mut Vec<UiAction>,
) {
    let frame = Frame::new()
        .fill(pal.canvas_bg)
        .inner_margin(Margin::symmetric(18, 16));
    egui::CentralPanel::default().frame(frame).show(ui, |ui| {
        crate::desktop::bento::paint_bento_dots(ui.painter(), ui.max_rect(), pal);
        let avail = ui.available_size();
        if avail.x < 720.0 {
            let slot = ui.painter().add(egui::Shape::Noop);
            let card = Frame::new()
                .fill(pal.card_bg)
                .stroke(Stroke::new(1.5, pal.tactile_ink))
                .corner_radius(egui::CornerRadius::same(12))
                .inner_margin(Margin::same(12));
            let top = card.show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                render_explorer_sidebar(ui, pal, app, true, actions);
            });
            ui.painter().set(
                slot,
                egui::Shape::rect_filled(
                    top.response.rect.translate(Vec2::splat(3.5)),
                    egui::CornerRadius::same(12),
                    pal.pop_pink,
                ),
            );
            ui.add_space(12.0);
            let rem = ui.available_rect_before_wrap();
            let main_rect = egui::Rect::from_min_size(
                rem.min,
                Vec2::new(
                    (rem.width() - 4.0).max(200.0),
                    (rem.height() - 4.0).max(200.0),
                ),
            );
            ui.allocate_rect(main_rect, egui::Sense::hover());
            render_bento_pane(ui, pal, main_rect, pal.pop_cyan, 14.0, |ui| {
                render_main_pane(ui, pal, app, actions)
            });
        } else {
            let g = ui.available_rect_before_wrap();
            let card_h = (g.height() - 4.0).max(200.0);
            let side_w = (g.width() * 0.28).clamp(276.0, 300.0);
            let main_w = (g.width() - side_w - 20.0).max(220.0);
            ui.allocate_rect(g, egui::Sense::hover());
            render_bento_pane(
                ui,
                pal,
                egui::Rect::from_min_size(g.min, Vec2::new(side_w, card_h)),
                pal.pop_pink,
                14.0,
                |ui| render_explorer_sidebar(ui, pal, app, false, actions),
            );
            render_bento_pane(
                ui,
                pal,
                egui::Rect::from_min_size(
                    egui::Pos2::new(g.min.x + side_w + 16.0, g.min.y),
                    Vec2::new(main_w, card_h),
                ),
                pal.pop_cyan,
                14.0,
                |ui| render_main_pane(ui, pal, app, actions),
            );
        }
    });
}
