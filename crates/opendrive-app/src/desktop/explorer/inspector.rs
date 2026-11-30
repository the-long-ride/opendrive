//! Selection-scoped inspector jobs, preview decoding, and stale-result handling.

use super::jobs::{send_job, ExplorerJobEvent};
use crate::desktop::ControlCenterApp;
use crate::runtime::explorer_inspector::{
    InspectorData, InspectorProgress, Preview, RecentActivity,
};
use eframe::egui;
use opendrive_sync::NodeId;
use std::fmt;
use uuid::Uuid;

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(crate) struct InspectorRequest {
    account: Uuid,
    node: NodeId,
    activity: bool,
    revision: u64,
}

pub(crate) enum InspectorResult {
    Metadata(Box<InspectorData>),
    Preview(Preview, Option<egui::ColorImage>),
    Activity(RecentActivity),
    Failed(String),
}

#[derive(Default)]
pub(super) struct InspectorState {
    request: Option<InspectorRequest>,
    cancel_pending: Option<tokio::sync::oneshot::Sender<()>>,
    revision: u64,
    pub(super) content: Option<Result<InspectorData, String>>,
    pub(super) texture: Option<egui::TextureHandle>,
    pub(super) narrow_open: bool,
    pub(super) authorizing: bool,
    pub(super) auth_link_ready: bool,
}

// ExplorerState can be cloned for a new view. Start fresh rather than retaining in-flight work.
impl Clone for InspectorState {
    fn clone(&self) -> Self {
        Self {
            narrow_open: self.narrow_open,
            ..Self::default()
        }
    }
}

impl fmt::Debug for InspectorState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("InspectorState")
            .field("request", &self.request)
            .field("pending", &self.cancel_pending.is_some())
            .finish_non_exhaustive()
    }
}

impl InspectorState {
    pub(super) fn is_loading(&self) -> bool {
        self.request.is_some() && self.content.is_none()
    }
}

impl ControlCenterApp {
    pub(crate) fn authorize_explorer_activity(&mut self) {
        if !self.explorer.open || !self.state.settings.explorer_details_panel {
            return;
        }
        let Some(account) = self
            .explorer
            .active_account_id
            .and_then(|id| self.find_account(id))
        else {
            return;
        };
        if self.auth_session.is_some() {
            self.set_err("Finish the current sign-in before enabling activity.");
            return;
        }
        match crate::runtime::auth_runner::start_activity_authorization(
            self.bridge.clone(),
            self.auth_endpoints.clone(),
            account,
            self.repaint_ctx.clone(),
        ) {
            Ok(session) => {
                self.auth_session = Some(session);
                self.set_ok("Authorizing Drive Activity");
            }
            Err(error) => self.set_err(error),
        }
    }

    pub(crate) fn reload_inspector(&mut self) {
        let inspector = &mut self.explorer.inspector;
        inspector.revision = inspector.revision.wrapping_add(1);
        inspector.content = None;
        inspector.texture = None;
    }

    fn inspector_request(&self) -> Option<InspectorRequest> {
        if !self.explorer.open || self.terminal_open || !self.state.settings.explorer_details_panel
        {
            return None;
        }
        let account = self.explorer.active_account_id?;
        let session = self.explorer.active_session()?;
        let node = match session.selected_ids.as_slice() {
            [node] => *node,
            [] if session.breadcrumbs.len() > 1 => session.breadcrumbs.last()?.0,
            _ => return None,
        };
        Some(InspectorRequest {
            account,
            node,
            revision: self.explorer.inspector.revision,
            activity: self
                .state
                .settings
                .explorer_activity_accounts
                .contains(&account),
        })
    }

    pub(crate) fn update_inspector(&mut self) {
        let request = self.inspector_request();
        let inspector = &mut self.explorer.inspector;
        let authorizing = self
            .auth_session
            .as_ref()
            .filter(|session| session.activity_upgrade);
        inspector.authorizing = authorizing.is_some();
        inspector.auth_link_ready = authorizing.is_some_and(|session| session.auth_url.is_some());
        if inspector.request == request {
            return;
        }
        inspector.request = request;
        inspector.content = None;
        inspector.texture = None;
        inspector.cancel_pending = None;

        let Some(request) = request else { return };
        let (cancel_tx, cancel_rx) = tokio::sync::oneshot::channel();
        inspector.cancel_pending = Some(cancel_tx);
        let bridge = self.bridge.clone();
        let tx = self.explorer_tx.clone();
        let ctx = self.repaint_ctx.clone();
        std::thread::spawn(move || {
            let publish = |result| {
                send_job(
                    &tx,
                    &ctx,
                    ExplorerJobEvent::Inspected(request, Box::new(result)),
                );
            };
            let result = bridge.inspect_explorer_item(
                request.account,
                request.node,
                cancel_rx,
                |progress| {
                    publish(match progress {
                        InspectorProgress::Metadata(data) => InspectorResult::Metadata(data),
                        InspectorProgress::Activity(activity) => {
                            InspectorResult::Activity(activity)
                        }
                        InspectorProgress::Preview(Preview::Image(image)) => {
                            let max_side = ctx.as_ref().map_or(2048, |ctx| {
                                ctx.input(|input| input.max_texture_side) as u32
                            });
                            let image = if image.width().max(image.height()) > max_side {
                                image.resize(
                                    max_side,
                                    max_side,
                                    image::imageops::FilterType::Triangle,
                                )
                            } else {
                                image
                            };
                            let rgba = image.into_rgba8();
                            let texture = egui::ColorImage::from_rgba_unmultiplied(
                                [rgba.width() as usize, rgba.height() as usize],
                                rgba.as_raw(),
                            );
                            InspectorResult::Preview(Preview::Unavailable, Some(texture))
                        }
                        InspectorProgress::Preview(preview) => {
                            InspectorResult::Preview(preview, None)
                        }
                    });
                },
            );
            if let Err(error) = result {
                publish(InspectorResult::Failed(error));
            }
        });
    }

    pub(crate) fn finish_inspection(&mut self, request: InspectorRequest, result: InspectorResult) {
        if self.inspector_request() != Some(request) {
            return;
        }
        let inspector = &mut self.explorer.inspector;
        match result {
            InspectorResult::Metadata(data) => inspector.content = Some(Ok(*data)),
            InspectorResult::Preview(preview, texture) => {
                if let Some(Ok(data)) = &mut inspector.content {
                    data.preview = preview;
                    inspector.texture = texture.and_then(|image| {
                        self.repaint_ctx.as_ref().map(|ctx| {
                            ctx.load_texture(
                                "explorer-preview",
                                image,
                                egui::TextureOptions::LINEAR,
                            )
                        })
                    });
                }
            }
            InspectorResult::Activity(activity) => {
                if let Some(Ok(data)) = &mut inspector.content {
                    data.activity = activity;
                }
            }
            InspectorResult::Failed(error) => inspector.content = Some(Err(error)),
        }
    }
}
