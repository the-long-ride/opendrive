//! Background group restore and confirmed permanent deletion in Trash.

use super::jobs::ExplorerJobEvent;
use crate::desktop::ControlCenterApp;
use crate::runtime::explorer_trash::{TrashMutation, TrashOutcome};
use opendrive_drive::RestoreStatus;
use uuid::Uuid;

impl ControlCenterApp {
    pub(super) fn spawn_trash_mutation(
        &mut self,
        account: Uuid,
        files: Vec<String>,
        mutation: TrashMutation,
    ) {
        if self
            .state
            .accounts
            .iter()
            .any(|a| a.id == account && a.read_only)
        {
            self.set_err("account is read-only");
            return;
        }
        self.explorer.trash.entry(account).or_default().changing = true;
        self.spawn_explorer_job(account, move |bridge| {
            let results = files
                .iter()
                .map(|id| bridge.change_explorer_trash(account, id, mutation))
                .collect();
            Ok(ExplorerJobEvent::TrashChanged {
                account,
                mutation,
                results,
            })
        });
    }

    pub(crate) fn finish_trash_change(
        &mut self,
        account: Uuid,
        mutation: TrashMutation,
        results: Vec<Result<TrashOutcome, String>>,
    ) {
        self.explorer.trash.entry(account).or_default().changing = false;
        if let Some(message) = trash_change_message(mutation, &results) {
            match message {
                Ok(message) => self.set_ok(message),
                Err(error) => self.set_err(error),
            }
        }
        if results.iter().any(Result::is_ok) {
            self.invalidate_account_folder_cache(account);
            if self.in_trash(account) {
                self.refresh_trash(account, false);
            } else if self.explorer.active_account_id == Some(account) {
                if let Some(folder) = self.explorer.current_folder_id(account) {
                    self.spawn_explorer_list(account, Some(folder), true);
                }
            }
        }
    }
}

fn trash_change_message(
    mutation: TrashMutation,
    results: &[Result<TrashOutcome, String>],
) -> Option<Result<String, String>> {
    const RESTORE_PARENT: &str = "Restore the parent folder to finish restoring this item";
    match results {
        [] => return None,
        [only] => {
            return Some(only.clone().map(|outcome| {
                match outcome {
                    TrashOutcome::Restore(RestoreStatus::Restored) => {
                        "Restored from Google Drive Trash"
                    }
                    TrashOutcome::Restore(RestoreStatus::ParentInTrash) => RESTORE_PARENT,
                    TrashOutcome::PermanentlyDeleted => "Permanently deleted from Google Drive",
                }
                .into()
            }))
        }
        _ => {}
    }
    let completed = results
        .iter()
        .filter(|result| {
            matches!(
                result,
                Ok(TrashOutcome::Restore(RestoreStatus::Restored)
                    | TrashOutcome::PermanentlyDeleted)
            )
        })
        .count();
    let summary = match mutation {
        TrashMutation::Restore => {
            format!("Restored {completed} of {} items from Trash", results.len())
        }
        TrashMutation::DeletePermanently => {
            format!("Permanently deleted {completed} of {} items", results.len())
        }
    };
    Some(if completed == results.len() {
        Ok(summary)
    } else {
        let error = results
            .iter()
            .find_map(|result| result.as_ref().err())
            .map_or(RESTORE_PARENT, String::as_str);
        Err(format!("{summary}. {error}"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{desktop::AccountExplorerSession, runtime::bridge::Bridge};
    use opendrive_core::Settings;

    #[test]
    fn single_mutations_report_success_parent_and_drive_errors() {
        assert_eq!(trash_change_message(TrashMutation::Restore, &[]), None);
        assert_eq!(
            trash_change_message(
                TrashMutation::Restore,
                &[Ok(TrashOutcome::Restore(RestoreStatus::Restored))]
            ),
            Some(Ok("Restored from Google Drive Trash".into()))
        );
        assert_eq!(
            trash_change_message(
                TrashMutation::Restore,
                &[Ok(TrashOutcome::Restore(RestoreStatus::ParentInTrash))]
            ),
            Some(Ok(
                "Restore the parent folder to finish restoring this item".into()
            ))
        );
        assert_eq!(
            trash_change_message(
                TrashMutation::DeletePermanently,
                &[Ok(TrashOutcome::PermanentlyDeleted)]
            ),
            Some(Ok("Permanently deleted from Google Drive".into()))
        );
        assert_eq!(
            trash_change_message(TrashMutation::Restore, &[Err("permission changed".into())]),
            Some(Err("permission changed".into()))
        );
    }

    #[test]
    fn batch_mutations_report_counts_and_choose_actionable_partial_errors() {
        assert_eq!(
            trash_change_message(
                TrashMutation::Restore,
                &[
                    Ok(TrashOutcome::Restore(RestoreStatus::Restored)),
                    Ok(TrashOutcome::Restore(RestoreStatus::Restored)),
                ]
            ),
            Some(Ok("Restored 2 of 2 items from Trash".into()))
        );
        assert_eq!(
            trash_change_message(
                TrashMutation::Restore,
                &[
                    Ok(TrashOutcome::Restore(RestoreStatus::ParentInTrash)),
                    Err("permission changed".into()),
                ]
            ),
            Some(Err(
                "Restored 0 of 2 items from Trash. permission changed".into()
            ))
        );
        assert_eq!(
            trash_change_message(
                TrashMutation::Restore,
                &[
                    Ok(TrashOutcome::Restore(RestoreStatus::ParentInTrash)),
                    Ok(TrashOutcome::Restore(RestoreStatus::ParentInTrash)),
                ]
            ),
            Some(Err(
                "Restored 0 of 2 items from Trash. Restore the parent folder to finish restoring this item"
                    .into()
            ))
        );
        assert_eq!(
            trash_change_message(
                TrashMutation::DeletePermanently,
                &[
                    Ok(TrashOutcome::PermanentlyDeleted),
                    Ok(TrashOutcome::PermanentlyDeleted),
                ]
            ),
            Some(Ok("Permanently deleted 2 of 2 items".into()))
        );
        assert_eq!(
            trash_change_message(
                TrashMutation::DeletePermanently,
                &[
                    Ok(TrashOutcome::PermanentlyDeleted),
                    Err("delete denied".into()),
                ]
            ),
            Some(Err("Permanently deleted 1 of 2 items. delete denied".into()))
        );
    }

    #[test]
    fn finishing_trash_changes_handles_empty_and_active_account_results() {
        let (bridge, _commands) = Bridge::new(Settings::default());
        let mut app = ControlCenterApp::new(bridge);
        let account = Uuid::new_v4();

        app.finish_trash_change(account, TrashMutation::Restore, Vec::new());
        assert!(app.notice.is_none());
        assert!(!app.explorer.trash.entry(account).or_default().changing);

        app.finish_trash_change(
            account,
            TrashMutation::Restore,
            vec![Ok(TrashOutcome::Restore(RestoreStatus::Restored))],
        );
        assert_eq!(
            app.notice.as_ref().map(|notice| notice.message.as_str()),
            Some("Restored from Google Drive Trash")
        );

        let mut session = AccountExplorerSession::default();
        session.breadcrumbs.push((42, "Folder".into()));
        app.explorer.sessions.insert(account, session);
        app.explorer.active_account_id = Some(account);
        app.finish_trash_change(
            account,
            TrashMutation::Restore,
            vec![Ok(TrashOutcome::Restore(RestoreStatus::Restored))],
        );
        assert_eq!(
            app.notice.as_ref().map(|notice| notice.message.as_str()),
            Some("Restored from Google Drive Trash")
        );
        assert!(app.explorer.is_listing(account, Some(42)));
        assert_eq!(app.explorer.sessions[&account].cache_epoch, 1);
    }
}
