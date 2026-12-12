//! Making or changing an event: a title, a start and an optional end with the app's own date
//! and time pickers, where, and what it is about.

use std::rc::Rc;

use adw::prelude::*;
use buccanet_sdk::{ChatMessage, EventInfo};
use gtk::glib;

use super::when::WhenPicker;
use crate::i18n::tr;
use crate::session::on_runtime;
use crate::ui::chat::Chat;
use crate::ui::{format, plain_toast};

/// An hour, in seconds: the first start offered is the next full hour.
const HOUR: i64 = 3600;

struct Form {
    title: adw::EntryRow,
    start: Rc<WhenPicker>,
    ends: adw::SwitchRow,
    end: Rc<WhenPicker>,
    place: adw::EntryRow,
    about: adw::EntryRow,
    save: gtk::Button,
}

pub fn new_event(chat: &Rc<Chat>) {
    open(chat, None);
}

pub fn edit_event(chat: &Rc<Chat>, message: &ChatMessage) {
    open(chat, Some(message.clone()));
}

pub(super) fn next_hour() -> glib::DateTime {
    let now = format::now();
    let unix = (now.to_unix() / HOUR + 1) * HOUR;
    glib::DateTime::from_unix_local(unix).unwrap_or(now)
}

fn open(chat: &Rc<Chat>, editing: Option<ChatMessage>) {
    let Some(room_id) = chat.composer.room() else { return };
    let info = editing.as_ref().and_then(|message| message.event.as_ref()).map(|event| event.info.clone());
    let form = Rc::new(Form::of(info.as_ref(), editing.is_some()));
    let title = if editing.is_some() { tr("Edit event") } else { tr("New event") };
    let dialog = adw::Dialog::builder().title(title).content_width(600).content_height(520).child(&form.view()).build();
    let (keeper, chat_handle, handle) = (form.clone(), chat.clone(), dialog.clone());
    form.save.connect_clicked(move |_| {
        let Some(info) = keeper.info() else {
            chat_handle.toasts.add_toast(plain_toast(&tr("An event needs a title and an end after its start.")));
            return;
        };
        handle.close();
        send(&chat_handle, room_id.clone(), editing.as_ref().map(|message| message.id.clone()), info);
    });
    dialog.present(Some(&chat.toasts));
    crate::ui::dialogs::focus_later(&form.title);
}

impl Form {
    /// A form holding `info` when it changes an event, else a new event at the next full hour.
    fn of(info: Option<&EventInfo>, editing: bool) -> Self {
        let start = info.and_then(|info| format::local_of_iso(&info.starts_at)).unwrap_or_else(next_hour);
        let end = info.and_then(|info| info.ends_at.as_deref()).and_then(format::local_of_iso);
        let text = |field: Option<&String>| field.cloned().unwrap_or_default();
        let form = Self {
            title: adw::EntryRow::builder().title(tr("Title")).text(info.map_or("", |info| info.title.as_str())).build(),
            start: WhenPicker::new(&start),
            ends: adw::SwitchRow::builder().title(tr("Ends")).active(end.is_some()).build(),
            end: WhenPicker::new(&end.clone().unwrap_or_else(|| start.add_hours(1).unwrap_or(start.clone()))),
            place: adw::EntryRow::builder().title(tr("Where")).text(text(info.and_then(|info| info.location.as_ref()))).build(),
            about: adw::EntryRow::builder().title(tr("About")).text(text(info.and_then(|info| info.description.as_ref()))).build(),
            save: gtk::Button::builder().label(if editing { tr("Save") } else { tr("Create") }).css_classes(["suggested-action"]).build(),
        };
        form.title.set_widget_name("event-title");
        form.save.set_widget_name("event-save");
        form
    }

    fn view(&self) -> adw::ToolbarView {
        let group = adw::PreferencesGroup::new();
        group.add(&self.title);
        let starts = adw::ActionRow::builder().title(tr("Starts")).build();
        starts.add_suffix(&self.start.widget);
        group.add(&starts);
        group.add(&self.ends);
        let ends = adw::ActionRow::builder().title(tr("Ends at")).build();
        ends.add_suffix(&self.end.widget);
        self.ends.bind_property("active", &ends, "visible").sync_create().build();
        group.add(&ends);
        group.add(&self.place);
        group.add(&self.about);
        let page = adw::PreferencesPage::new();
        page.add(&group);
        let header = adw::HeaderBar::new();
        header.pack_end(&self.save);
        let view = adw::ToolbarView::new();
        view.add_top_bar(&header);
        view.set_content(Some(&page));
        view
    }

    /// The event as filled in, when it holds a title and its end comes after its start.
    fn info(&self) -> Option<EventInfo> {
        let title = self.title.text().trim().to_string();
        let starts = self.start.local()?;
        let ends = self.ends.is_active().then(|| self.end.local()).flatten();
        if title.is_empty() || ends.as_ref().is_some_and(|end| end.to_unix() <= starts.to_unix()) {
            return None;
        }
        let text = |entry: &adw::EntryRow| Some(entry.text().trim().to_string()).filter(|text| !text.is_empty());
        Some(EventInfo {
            title,
            starts_at: super::when::rfc3339(&starts)?,
            ends_at: ends.as_ref().and_then(super::when::rfc3339),
            location: text(&self.place),
            description: text(&self.about),
            cancelled: false,
        })
    }
}

fn send(chat: &Rc<Chat>, room_id: String, editing: Option<String>, info: EventInfo) {
    let (chat, client) = (chat.clone(), chat.client.clone());
    glib::spawn_future_local(async move {
        let changed = editing.is_some();
        let sent = on_runtime(async move {
            match editing {
                Some(id) => client.update_event(&room_id, &id, info).await,
                None => client.queue_event(&room_id, info).await,
            }
        })
        .await;
        match sent {
            Ok(message) => {
                chat.reminders.plan(&chat, &message);
                if changed {
                    chat.conversation.replace(message);
                } else {
                    chat.conversation.add(message);
                }
            }
            Err(error) => chat.toasts.add_toast(plain_toast(&crate::ui::failure_text(&error))),
        }
    });
}
