//! What this device shares, in Preferences: typing and read receipts on or off, then who sees
//! the person's online status and photo, each a choice of three with a line saying what it
//! does. The SDK applies the choices to what it sends; a photo taken back is removed where it
//! went.

use std::cell::Cell;
use std::rc::Rc;

use adw::prelude::*;
use buccanet_sdk::{Audience, Privacy};
use gtk::glib;

use super::chat::Chat;
use crate::i18n::tr;
use crate::session::on_runtime;

const AUDIENCES: [Audience; 3] = [Audience::Everyone, Audience::Contacts, Audience::Nobody];

/// One audience choice: its title, the name its rows are found by, and the line under each of
/// Everyone, My contacts and Nobody.
struct Choice {
    title: String,
    name: &'static str,
    lines: [String; 3],
}

/// The privacy as last chosen, saved whole on every change.
struct Choices {
    chat: Rc<Chat>,
    current: Cell<Privacy>,
}

impl Choices {
    fn change(&self, change: impl FnOnce(&mut Privacy)) {
        let mut privacy = self.current.get();
        change(&mut privacy);
        self.current.set(privacy);
        let client = self.chat.client.clone();
        glib::spawn_future_local(on_runtime(async move { client.set_privacy(privacy).await }));
    }
}

/// What may be shared: typing and read receipts, then online status and photo.
pub fn groups(chat: &Rc<Chat>, privacy: Privacy) -> [adw::PreferencesGroup; 3] {
    let choices = Rc::new(Choices { chat: chat.clone(), current: Cell::new(privacy) });
    [sharing(&choices, privacy), presence(&choices, privacy.presence), photo(&choices, privacy.photo)]
}

fn sharing(choices: &Rc<Choices>, privacy: Privacy) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder()
        .title(tr("Privacy"))
        .description(tr("What you stop sharing, you stop seeing from others too."))
        .build();
    let typing = switch(&tr("Typing"), &tr("Members see when you type."), privacy.share_typing, "share-typing");
    let held = choices.clone();
    typing.connect_active_notify(move |row| {
        let on = row.is_active();
        held.change(|privacy| privacy.share_typing = on);
    });
    let read = switch(&tr("Read receipts"), &tr("Members see how far you read."), privacy.share_read, "share-read");
    let held = choices.clone();
    read.connect_active_notify(move |row| {
        let on = row.is_active();
        held.change(|privacy| privacy.share_read = on);
    });
    group.add(&typing);
    group.add(&read);
    group
}

fn switch(title: &str, subtitle: &str, active: bool, name: &str) -> adw::SwitchRow {
    let row = adw::SwitchRow::builder().title(title).subtitle(subtitle).active(active).build();
    row.set_widget_name(name);
    row
}

fn presence(choices: &Rc<Choices>, chosen: Audience) -> adw::PreferencesGroup {
    let lines = [
        tr("Members of every room you share see when you are online."),
        tr("Only rooms where every member is your contact see it."),
        tr("Nobody sees it, and you no longer see when others are online."),
    ];
    let choice = Choice { title: tr("Online status"), name: "presence", lines };
    let held = choices.clone();
    audience_group(choice, chosen, move |audience| held.change(|privacy| privacy.presence = audience))
}

fn photo(choices: &Rc<Choices>, chosen: Audience) -> adw::PreferencesGroup {
    let lines = [
        tr("Every room you share gets your photo."),
        tr("Only rooms where every member is your contact get it. The others see your initials."),
        tr("Only your own devices keep it. Rooms see your initials, and copies already sent are removed."),
    ];
    let choice = Choice { title: tr("Profile photo"), name: "photo", lines };
    let held = choices.clone();
    audience_group(choice, chosen, move |audience| held.change(|privacy| privacy.photo = audience))
}

/// A radio list of the three audiences, each with the line saying what it does.
fn audience_group(choice: Choice, chosen: Audience, picked: impl Fn(Audience) + Clone + 'static) -> adw::PreferencesGroup {
    let Choice { title, name, lines } = choice;
    let group = adw::PreferencesGroup::builder().title(title).build();
    let names = [tr("Everyone"), tr("My contacts"), tr("Nobody")];
    let mut first: Option<gtk::CheckButton> = None;
    for ((audience, label), line) in AUDIENCES.into_iter().zip(names).zip(lines) {
        let check = gtk::CheckButton::builder().active(audience == chosen).valign(gtk::Align::Center).build();
        check.set_group(first.as_ref());
        let row = adw::ActionRow::builder().title(label).subtitle(line).activatable_widget(&check).build();
        row.set_widget_name(&format!("{name}-{}", audience_key(audience)));
        row.add_prefix(&check);
        let picked = picked.clone();
        check.connect_toggled(move |check| {
            if check.is_active() {
                picked(audience);
            }
        });
        group.add(&row);
        first.get_or_insert(check);
    }
    group
}

fn audience_key(audience: Audience) -> &'static str {
    match audience {
        Audience::Everyone => "everyone",
        Audience::Contacts => "contacts",
        Audience::Nobody => "nobody",
    }
}
