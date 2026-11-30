//! Explorer account navigation and session activation.

use crate::desktop::ControlCenterApp;
use uuid::Uuid;

impl ControlCenterApp {
    pub(crate) fn open_account_explorer(&mut self, id_str: &str) {
        if id_str.trim().is_empty() {
            if let Some(first) = self.state.accounts.first().map(|a| a.id.to_string()) {
                return self.open_account_explorer(&first);
            }
            self.explorer.open = true;
            self.explorer.active_account_id = None;
            self.drawer_open = false;
            self.reauth_account_id = None;
            return;
        }
        let Ok(acct_id) = Uuid::parse_str(id_str.trim()) else {
            self.set_err("Invalid account ID");
            return;
        };
        if !self.state.accounts.iter().any(|a| a.id == acct_id) {
            self.set_err("Account not found");
            return;
        }
        self.explorer.open = true;
        if self.explorer.active_account_id != Some(acct_id) {
            self.explorer.modal = None;
            self.explorer.cancel_collaboration_link_copy();
            self.explorer.favorite_open_request = None;
        }
        self.explorer.active_account_id = Some(acct_id);
        self.drawer_open = false;
        self.reauth_account_id = None;
        if let Some(scope) = self
            .explorer
            .active_session()
            .map(|s| s.scope)
            .filter(|s| s.is_virtual())
        {
            self.refresh_virtual_scope(acct_id, scope);
            return;
        }
        if self
            .explorer
            .sessions
            .get(&acct_id)
            .is_some_and(|s| s.loaded)
        {
            if !self.state.settings.explorer_folder_cache {
                if let Some(fid) = self.explorer.current_folder_id(acct_id) {
                    self.navigate_explorer_folder(acct_id, fid);
                }
            }
            return;
        }
        match self.bridge.explorer_root_node(acct_id) {
            Ok(root_id) => {
                let session = self.explorer.sessions.entry(acct_id).or_default();
                if session.breadcrumbs.is_empty() {
                    session.breadcrumbs.push((root_id, "My Drive".into()));
                }
                let target = session.breadcrumbs.last().map(|(id, _)| *id);
                self.spawn_explorer_list(acct_id, target, false);
            }
            Err(err) => self.set_err(err),
        }
    }
}
