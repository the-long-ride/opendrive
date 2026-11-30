//! Desktop language and Google Cloud Console actions.

use super::ControlCenterApp;
use opendrive_core::UiLanguage;

const CLOUD_CONSOLE_URL: &str = "https://console.cloud.google.com/";

impl ControlCenterApp {
    pub fn open_cloud_console(&mut self) {
        if let Err(err) = (self.auth_endpoints.browser_opener)(CLOUD_CONSOLE_URL) {
            self.set_err(format!("Could not open browser: {err}"));
        }
    }

    pub(super) fn copy_cloud_console_link(&mut self) {
        self.pending_clipboard = Some(CLOUD_CONSOLE_URL.into());
        self.set_ok(crate::design::i18n::translate(
            self.state.settings.ui_language,
            "Google Cloud Console link copied",
        ));
    }

    pub(super) fn set_ui_language(&mut self, language: UiLanguage) {
        match self
            .bridge
            .modify_settings(|settings| settings.ui_language = language, |_| Ok(()))
        {
            Ok(state) => self.state = state,
            Err(error) => self.set_err(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::UiAction;
    use crate::runtime::ui::build_bridge_in_dirs;
    use opendrive_core::{load_settings, AppController, Settings};

    #[test]
    fn language_persists_and_console_copy_uses_the_same_url() {
        let profile = tempfile::tempdir().unwrap();
        let bridge = build_bridge_in_dirs(
            AppController::new(Settings::default()),
            Some(profile.path().to_path_buf()),
            None,
        )
        .unwrap();
        let mut app = ControlCenterApp::new(bridge);
        assert_eq!(app.state.settings.ui_language, UiLanguage::English);
        app.apply_action(UiAction::SetUiLanguage(UiLanguage::Vietnamese));
        assert_eq!(app.state.settings.ui_language, UiLanguage::Vietnamese);
        assert_eq!(
            load_settings(profile.path()).unwrap().ui_language,
            UiLanguage::Vietnamese
        );
        app.apply_action(UiAction::CopyCloudConsoleLink);
        assert_eq!(app.pending_clipboard.as_deref(), Some(CLOUD_CONSOLE_URL));
        assert_eq!(
            app.notice.unwrap().message,
            "Đã sao chép liên kết Google Cloud Console"
        );
    }
}
