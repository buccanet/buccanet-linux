//! Step 3: how the group runs. Whether joins wait for an admin's approval, chosen once here; then
//! who may write, whether messages disappear, and whether new members receive earlier messages,
//! which admins change later in Group settings.

use adw::prelude::*;
use buccanet_sdk::{RoomPolicy, SettingsEdit};

use crate::i18n::tr;
use crate::ui::room_info::rows;

/// What a new room holds before any change: everyone writes, nothing disappears, history shared.
const FRESH: (bool, u32, bool) = (false, 0, true);

pub struct RulesStep {
    pub widget: adw::PreferencesPage,
    approval: adw::SwitchRow,
    writers: adw::ComboRow,
    disappearing: adw::ComboRow,
    history: adw::SwitchRow,
}

impl RulesStep {
    pub fn new() -> Self {
        let step = Self {
            widget: adw::PreferencesPage::new(),
            approval: adw::SwitchRow::builder()
                .title(tr("Approve who joins"))
                .subtitle(tr("Someone joining with a link waits for an admin."))
                .active(RoomPolicy::default().approval)
                .build(),
            writers: rows::writers_row(FRESH.0),
            disappearing: rows::disappearing_row(FRESH.1),
            history: rows::history_row(FRESH.2),
        };
        step.approval.set_widget_name("group-approval");
        let once = adw::PreferencesGroup::builder().description(tr("Chosen once, when the group is created.")).build();
        once.add(&step.approval);
        step.widget.add(&once);
        let group = adw::PreferencesGroup::builder().description(tr("Admins can change these later in Group settings.")).build();
        group.add(&step.writers);
        group.add(&step.disappearing);
        group.add(&step.history);
        step.widget.add(&group);
        step
    }

    pub fn policy(&self) -> RoomPolicy {
        RoomPolicy { approval: self.approval.is_active(), ..RoomPolicy::default() }
    }

    pub fn settings(&self) -> SettingsEdit {
        settings_of((rows::admins_only_of(&self.writers), rows::disappearing_of(&self.disappearing), self.history.is_active()))
    }
}

/// Only what differs from a new room, so creating the group posts no needless change.
fn settings_of((admins_only, disappearing_secs, share_history): (bool, u32, bool)) -> SettingsEdit {
    SettingsEdit {
        admins_only: (admins_only != FRESH.0).then_some(admins_only),
        disappearing_secs: (disappearing_secs != FRESH.1).then_some(disappearing_secs),
        share_history: (share_history != FRESH.2).then_some(share_history),
        listed: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn untouched_rules_change_nothing() {
        assert_eq!(settings_of(FRESH), SettingsEdit::default());
    }

    #[test]
    fn each_changed_rule_is_carried() {
        let edit = settings_of((true, 86_400, false));
        assert_eq!((edit.admins_only, edit.disappearing_secs, edit.share_history), (Some(true), Some(86_400), Some(false)));
    }
}
