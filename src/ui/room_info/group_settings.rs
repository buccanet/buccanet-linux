//! Group settings, a row in the group's details that opens their page, as WhatsApp has it: who
//! may send messages, how long messages last, whether new members see earlier messages, whether
//! admins approve who joins, and for admins the invite links they made. Every member opens
//! it; only admins change what it holds.

use std::rc::Rc;

use adw::prelude::*;
use buccanet_sdk::RoomInfo;

use crate::i18n::tr;
use crate::ui::chat::Chat;

/// The row that opens the group settings.
pub fn entry(chat: &Rc<Chat>, dialog: &adw::PreferencesDialog, room: &RoomInfo) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::new();
    let row = adw::ActionRow::builder().title(tr("Group settings")).activatable(true).build();
    row.set_widget_name("group-settings");
    row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
    let (chat, sheet, shown) = (chat.clone(), dialog.clone(), room.clone());
    row.connect_activated(move |_| sheet.push_subpage(&page(&chat, &sheet, &shown)));
    group.add(&row);
    group
}

fn page(chat: &Rc<Chat>, dialog: &adw::PreferencesDialog, room: &RoomInfo) -> adw::NavigationPage {
    let content = adw::PreferencesPage::new();
    content.add(&super::settings::group(chat, dialog, room));
    content.add(&approval(room));
    if super::manages(room) {
        content.add(&super::invite_links::group(chat, dialog, room));
    }
    let view = adw::ToolbarView::new();
    view.add_top_bar(&adw::HeaderBar::new());
    view.set_content(Some(&content));
    adw::NavigationPage::builder().title(tr("Group settings")).child(&view).build()
}

/// Whether an admin lets each new member in, which the group's creator chose for good.
fn approval(room: &RoomInfo) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder().description(tr("Chosen when the group was created.")).build();
    let (state, how) = if room.policy.approval {
        (tr("On"), tr("Someone joining with a link waits for an admin."))
    } else {
        (tr("Off"), tr("Whoever opens an invite link joins."))
    };
    let row = adw::ActionRow::builder().title(tr("Approve who joins")).subtitle(how).build();
    row.add_suffix(&gtk::Label::builder().label(state).css_classes(["dim-label"]).build());
    group.add(&row);
    group
}
