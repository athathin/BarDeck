//! Focus transitions while an app shows a menu for its tray icon.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MenuFocus {
    #[default]
    Waiting,
    App,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Foreground {
    Panel,
    Owner,
    Elsewhere,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    KeepWaiting,
    TrackOwner,
    WaitForExit,
    Clear,
    Close,
    Restore,
}

impl MenuFocus {
    /// `returned`: the keyboard is back with the program that had it before the panel, and the pointer is still on the panel.
    pub fn change(self, foreground: Foreground, settled: bool, owner_alive: bool, returned: bool) -> Action {
        match (self, foreground, settled) {
            (_, Foreground::Owner, _) => Action::TrackOwner,
            (Self::App, Foreground::Panel, _) | (_, Foreground::Panel, true) => Action::Clear,
            (Self::Waiting, _, false) => Action::KeepWaiting,
            (Self::App, Foreground::Elsewhere, false) => Action::WaitForExit,
            (Self::App, Foreground::Elsewhere, true) if !owner_alive || returned => Action::Restore,
            (_, Foreground::Elsewhere, true) => Action::Close,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panel_activation_during_a_second_click_does_not_cancel_the_handoff() {
        assert_eq!(MenuFocus::Waiting.change(Foreground::Panel, false, true, false), Action::KeepWaiting);
        assert_eq!(MenuFocus::Waiting.change(Foreground::Owner, false, true, false), Action::TrackOwner);
        assert_eq!(MenuFocus::App.change(Foreground::Panel, false, true, false), Action::Clear);
    }

    #[test]
    fn exit_returns_to_the_tray_but_switching_away_dismisses_it() {
        assert_eq!(MenuFocus::App.change(Foreground::Elsewhere, false, true, false), Action::WaitForExit);
        assert_eq!(MenuFocus::App.change(Foreground::Elsewhere, true, false, false), Action::Restore);
        assert_eq!(MenuFocus::App.change(Foreground::Elsewhere, true, true, false), Action::Close);
        assert_eq!(MenuFocus::Waiting.change(Foreground::Elsewhere, true, false, false), Action::Close);
    }

    /// Discord's own menu gives the keyboard to whoever had it before, also when it was closed by the next click on the panel.
    #[test]
    fn a_menu_closed_by_a_click_on_the_panel_leaves_the_panel_open() {
        assert_eq!(MenuFocus::App.change(Foreground::Elsewhere, false, true, true), Action::WaitForExit);
        assert_eq!(MenuFocus::App.change(Foreground::Elsewhere, true, true, true), Action::Restore);
        assert_eq!(MenuFocus::App.change(Foreground::Owner, true, true, true), Action::TrackOwner);
    }
}
