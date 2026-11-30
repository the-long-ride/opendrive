//! Selection shared by the Favorites and Trash lists.

use super::{favorites::FavoriteAction, trash::TrashAction, ExplorerScope};
use crate::desktop::UiAction;
use eframe::egui::{Context, Key, Popup};

pub(super) fn handle_shortcuts(ctx: &Context, scope: ExplorerScope, actions: &mut Vec<UiAction>) {
    if Popup::is_any_open(ctx) {
        return;
    }
    let (all, clear) = ctx.input(|input| {
        (
            (input.modifiers.command || input.modifiers.ctrl) && input.key_pressed(Key::A),
            input.key_pressed(Key::Escape),
        )
    });
    match scope {
        ExplorerScope::Favorites if all => {
            actions.push(UiAction::Favorites(FavoriteAction::SelectAll))
        }
        ExplorerScope::Favorites if clear => {
            actions.push(UiAction::Favorites(FavoriteAction::Select(None)))
        }
        ExplorerScope::Trash if all => actions.push(UiAction::Trash(TrashAction::SelectAll)),
        ExplorerScope::Trash if clear => actions.push(UiAction::Trash(TrashAction::Select(None))),
        _ => {}
    }
}

#[derive(Debug, Clone)]
pub(super) struct ScopeSelection<T> {
    pub(super) ids: Vec<T>,
    anchor: Option<T>,
}

impl<T> Default for ScopeSelection<T> {
    fn default() -> Self {
        Self {
            ids: Vec::new(),
            anchor: None,
        }
    }
}

impl<T: Clone + PartialEq> ScopeSelection<T> {
    pub(super) fn select(&mut self, id: Option<T>) {
        self.anchor = id.clone();
        self.ids = id.into_iter().collect();
    }

    pub(super) fn toggle(&mut self, id: T) {
        self.anchor = Some(id.clone());
        if let Some(index) = self.ids.iter().position(|existing| *existing == id) {
            self.ids.remove(index);
        } else {
            self.ids.push(id);
        }
    }

    pub(super) fn single(&self) -> Option<&T> {
        match self.ids.as_slice() {
            [id] => Some(id),
            _ => None,
        }
    }

    pub(super) fn all(&mut self, ids: Vec<T>) {
        self.anchor = ids.first().cloned();
        self.ids = ids;
    }

    pub(super) fn range(&mut self, target: &T, visible: &[T], additive: bool) {
        let Some(end) = visible.iter().position(|id| id == target) else {
            return;
        };
        let start = self
            .anchor
            .as_ref()
            .and_then(|anchor| visible.iter().position(|id| id == anchor))
            .unwrap_or(end);
        self.anchor = Some(visible[start].clone());
        let range = &visible[start.min(end)..=start.max(end)];
        if additive {
            for id in range {
                if !self.ids.contains(id) {
                    self.ids.push(id.clone());
                }
            }
        } else {
            self.ids = range.to_vec();
        }
    }

    pub(super) fn retain(&mut self, visible: &[T]) {
        self.ids.retain(|id| visible.contains(id));
        if self.anchor.as_ref().is_some_and(|id| !visible.contains(id)) {
            self.anchor = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Event, Modifiers, RawInput, Vec2};

    #[test]
    fn selection_tracks_single_toggle_all_and_visible_ranges() {
        let mut selection = ScopeSelection::<String>::default();
        assert_eq!(selection.single(), None);

        selection.select(Some("b".into()));
        assert_eq!(selection.single().map(String::as_str), Some("b"));
        selection.toggle("b".into());
        assert!(selection.ids.is_empty());
        selection.toggle("a".into());
        selection.toggle("c".into());
        assert_eq!(selection.single(), None);

        let visible = ["a", "b", "c", "d"].map(str::to_owned);
        selection.select(Some("b".into()));
        selection.range(&"d".into(), &visible, false);
        assert_eq!(selection.ids, ["b", "c", "d"]);

        selection.range(&"c".into(), &visible, true);
        assert_eq!(selection.ids, ["b", "c", "d"]);
        selection.toggle("a".into());
        selection.range(&"d".into(), &visible, true);
        assert_eq!(selection.ids, ["b", "c", "d", "a"]);

        selection.select(Some("a".into()));
        selection.range(&"d".into(), &visible, true);
        assert_eq!(selection.ids, ["a", "b", "c", "d"]);
    }

    #[test]
    fn range_uses_target_when_anchor_is_hidden_and_ignores_hidden_targets() {
        let visible = ["a", "b", "c"].map(str::to_owned);
        let mut selection = ScopeSelection::default();
        selection.all(vec!["hidden".to_owned()]);
        selection.range(&"b".into(), &visible, false);
        assert_eq!(selection.ids, ["b"]);

        selection.range(&"hidden".into(), &visible, false);
        assert_eq!(selection.ids, ["b"]);
        selection.retain(&visible[..1]);
        assert!(selection.ids.is_empty());
        selection.range(&"c".into(), &visible, false);
        assert_eq!(selection.ids, ["c"]);
        selection.all(Vec::new());
        assert!(selection.ids.is_empty());
        selection.select(None);
        assert_eq!(selection.single(), None);
    }

    #[test]
    fn selection_shortcuts_select_and_clear_the_active_virtual_scope() {
        #[derive(Clone, Copy)]
        enum Expected {
            FavoritesAll,
            FavoritesClear,
            TrashAll,
            TrashClear,
            None,
        }
        let cases = [
            (
                ExplorerScope::Favorites,
                [
                    (Key::A, Modifiers::CTRL, Expected::FavoritesAll),
                    (Key::Escape, Modifiers::NONE, Expected::FavoritesClear),
                    (Key::A, Modifiers::NONE, Expected::None),
                ],
            ),
            (
                ExplorerScope::Trash,
                [
                    (Key::A, Modifiers::CTRL, Expected::TrashAll),
                    (Key::Escape, Modifiers::NONE, Expected::TrashClear),
                    (Key::A, Modifiers::NONE, Expected::None),
                ],
            ),
            (
                ExplorerScope::MyDrive,
                [
                    (Key::A, Modifiers::CTRL, Expected::None),
                    (Key::Escape, Modifiers::NONE, Expected::None),
                    (Key::A, Modifiers::NONE, Expected::None),
                ],
            ),
        ];
        for (scope, keys) in cases {
            for (key, modifiers, expected) in keys {
                let ctx = Context::default();
                let mut actions = Vec::new();
                let mut events = Vec::new();
                if modifiers != Modifiers::NONE {
                    events.push(Event::ModifiersChanged(modifiers));
                }
                events.push(Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers,
                });
                let input = RawInput {
                    events,
                    screen_rect: Some(eframe::egui::Rect::from_min_size(
                        eframe::egui::Pos2::ZERO,
                        Vec2::splat(300.0),
                    )),
                    ..Default::default()
                };
                let mut popup_open = false;
                let mut key_pressed = false;
                let mut current_modifiers = Modifiers::NONE;
                let mut output = ctx.run_ui(input, |ui| {
                    popup_open = Popup::is_any_open(ui.ctx());
                    ui.input(|input| {
                        key_pressed = input.key_pressed(key);
                        current_modifiers = input.modifiers;
                    });
                    handle_shortcuts(ui.ctx(), scope, &mut actions);
                });
                output.textures_delta.clear();
                match expected {
                    Expected::FavoritesAll => assert!(
                        matches!(
                            actions.as_slice(),
                            [UiAction::Favorites(FavoriteAction::SelectAll)]
                        ),
                        "popup={popup_open}, key={key_pressed}, modifiers={current_modifiers:?}"
                    ),
                    Expected::FavoritesClear => assert!(matches!(
                        actions.as_slice(),
                        [UiAction::Favorites(FavoriteAction::Select(None))]
                    )),
                    Expected::TrashAll => assert!(matches!(
                        actions.as_slice(),
                        [UiAction::Trash(TrashAction::SelectAll)]
                    )),
                    Expected::TrashClear => assert!(matches!(
                        actions.as_slice(),
                        [UiAction::Trash(TrashAction::Select(None))]
                    )),
                    Expected::None => assert!(actions.is_empty()),
                }
            }
        }
    }

    #[test]
    fn open_popups_block_virtual_scope_selection_shortcuts() {
        let ctx = Context::default();
        Popup::open_id(&ctx, eframe::egui::Id::NULL);
        let mut actions = Vec::new();
        let input = RawInput {
            events: [Key::A, Key::Escape]
                .into_iter()
                .map(|key| Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::CTRL,
                })
                .collect(),
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            handle_shortcuts(ui.ctx(), ExplorerScope::Favorites, &mut actions)
        });
        output.textures_delta.clear();
        assert!(Popup::is_any_open(&ctx));
        assert!(actions.is_empty());
    }
}
