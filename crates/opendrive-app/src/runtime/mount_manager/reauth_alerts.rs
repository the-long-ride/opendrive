//! Confirmed OAuth expiry notifications, including wakeup for an idle desktop.

use crate::runtime::bridge::Bridge;
use eframe::egui;
use opendrive_auth::SecretStore;
use opendrive_core::{Account, AccountStatus, AppController};
use std::collections::VecDeque;
use std::sync::Mutex;
use uuid::Uuid;

pub(crate) const SESSION_EXPIRED: &str = "Google Drive sign-in expired. Sign in again to continue.";

#[derive(Default)]
pub(super) struct ReauthAlerts {
    pending: Mutex<VecDeque<Uuid>>,
    repaint: Mutex<Option<egui::Context>>,
}

impl ReauthAlerts {
    pub(super) fn invalid_grant(
        &self,
        ctrl: &Mutex<AppController>,
        secrets: &dyn SecretStore,
        account: &Account,
        rejected_token: &str,
    ) {
        {
            let mut ctrl = ctrl.lock().expect("controller lock");
            let Ok(current) = ctrl.accounts.get_account_mut(account.id) else {
                return;
            };
            if !current.enabled
                || current.status != AccountStatus::Connected
                || current.credential_set_id != account.credential_set_id
                || !matches!(secrets.load_refresh_token(account.id), Ok(Some(token)) if token == rejected_token)
            {
                return;
            }
            // An older in-flight response must not invalidate a newer sign-in.
            // Transition once; another failure for the same session won't enqueue.
            current.status = AccountStatus::NeedsReauth;
        }
        let mut pending = self.pending.lock().expect("reauth alerts");
        if !pending.contains(&account.id) {
            pending.push_back(account.id);
        }
        drop(pending);
        let ctx = self.repaint.lock().expect("reauth repaint").clone();
        if let Some(ctx) = ctx {
            ctx.request_repaint();
        }
    }
}

impl Bridge {
    pub(crate) fn observe_reauth_alerts(&self, ctx: &egui::Context) {
        *self.mounts.reauth.repaint.lock().expect("reauth repaint") = Some(ctx.clone());
    }

    pub(crate) fn take_expired_account(&self) -> Option<Uuid> {
        self.mounts
            .reauth
            .pending
            .lock()
            .expect("reauth alerts")
            .pop_front()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expired_accounts_queue_once_and_replaced_credentials_reject_stale_notices() {
        let ctrl = Mutex::new(AppController::new(Default::default()));
        let secrets = opendrive_auth::MemorySecretStore::new();
        let alerts = ReauthAlerts::default();
        let account = |name: &str| Account {
            id: Uuid::new_v4(),
            nickname: name.into(),
            email: "test@example.com".into(),
            credential_set_id: Uuid::new_v4(),
            folder_name: name.into(),
            read_only: false,
            enabled: true,
            status: AccountStatus::Connected,
            storage_used: 0,
            storage_quota: 0,
            avatar_url: None,
        };
        let (first, second) = (account("first"), account("second"));
        for item in [&first, &second] {
            ctrl.lock().unwrap().accounts.add_account(item.clone());
            secrets
                .store_refresh_token(item.id, "test-original")
                .unwrap();
        }
        alerts.invalid_grant(&ctrl, &secrets, &first, "test-original");
        alerts.invalid_grant(&ctrl, &secrets, &first, "test-original");
        secrets
            .store_refresh_token(second.id, "test-rotated")
            .unwrap();
        alerts.invalid_grant(&ctrl, &secrets, &second, "test-original");
        assert_eq!(*alerts.pending.lock().unwrap(), VecDeque::from([first.id]));
        assert_eq!(
            ctrl.lock()
                .unwrap()
                .accounts
                .get_account(second.id)
                .unwrap()
                .status,
            AccountStatus::Connected
        );

        alerts.invalid_grant(&ctrl, &secrets, &second, "test-rotated");
        assert_eq!(
            *alerts.pending.lock().unwrap(),
            VecDeque::from([first.id, second.id])
        );
    }
}
