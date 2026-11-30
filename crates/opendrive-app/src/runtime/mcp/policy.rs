//! Process-lifetime MCP grants with per-account authorization.

use crate::runtime::bridge::{AppStateResponse, Bridge};
use uuid::Uuid;

#[derive(Clone)]
pub struct SessionGrant {
    pub(super) account: Option<Uuid>,
    write: bool,
    identity: Option<(String, Uuid)>,
}

impl SessionGrant {
    pub fn new(account: Option<Uuid>, write: bool) -> Result<Self, &'static str> {
        if write && account.is_none() {
            return Err("A write grant requires one explicit account");
        }
        Ok(Self {
            account,
            write,
            identity: None,
        })
    }

    pub(super) fn bind(mut self, bridge: &Bridge) -> Result<Self, &'static str> {
        if let Some(account) = self.account {
            self.identity = bridge.with_controller(|ctrl| {
                ctrl.accounts
                    .get_account(account)
                    .ok()
                    .map(|item| (item.email.clone(), item.credential_set_id))
            });
            self.authorize(bridge, account, self.write)?;
        }
        Ok(self)
    }

    pub fn authorize(
        &self,
        bridge: &Bridge,
        account: Uuid,
        write: bool,
    ) -> Result<(), &'static str> {
        if self.account != Some(account) {
            return Err("Account outside this MCP session");
        }
        if write && !self.write {
            return Err("This MCP session is read-only");
        }
        let (live, allowed_in_memory) = bridge
            .with_controller(|ctrl| {
                ctrl.accounts.get_account(account).ok().map(|item| {
                    (
                        item.clone(),
                        !item.read_only && ctrl.settings.mcp_write_accounts.contains(&account),
                    )
                })
            })
            .ok_or("Account unavailable")?;
        if self.identity.as_ref().is_some_and(|(email, credentials)| {
            live.email != *email || live.credential_set_id != *credentials
        }) || !live.enabled
        {
            return Err("Account changed or disabled; restart this MCP session");
        }
        if let Some(config) = &bridge.config_dir {
            let accounts =
                opendrive_core::load_accounts(config).map_err(|_| "Account unavailable")?;
            let account_config = accounts
                .iter()
                .find(|item| item.id == account)
                .ok_or("Account unavailable")?;
            if !account_config.enabled
                || account_config.email != live.email
                || account_config.credential_set_id != live.credential_set_id
            {
                return Err("Account changed or disabled; restart this MCP session");
            }
            if write {
                let settings = opendrive_core::load_settings(config)
                    .map_err(|_| "MCP preferences unavailable")?;
                if account_config.read_only || !settings.mcp_write_accounts.contains(&account) {
                    return Err("MCP writes are disabled for this account");
                }
            }
        }
        if write && !allowed_in_memory {
            return Err("MCP writes are disabled for this account");
        }
        Ok(())
    }
}

impl Bridge {
    pub fn set_mcp_writes(&self, account: Uuid, enabled: bool) -> Result<AppStateResponse, String> {
        if enabled {
            self.with_controller(|ctrl| {
                let account = ctrl
                    .accounts
                    .get_account(account)
                    .map_err(|_| "account not found")?;
                if !account.enabled {
                    return Err("account is paused");
                }
                if account.read_only {
                    return Err("account is read-only");
                }
                Ok(())
            })?;
        }
        self.modify_settings(
            |settings| {
                if enabled {
                    settings.mcp_write_accounts.insert(account);
                } else {
                    settings.mcp_write_accounts.remove(&account);
                }
            },
            |_| Ok(()),
        )
    }
}
