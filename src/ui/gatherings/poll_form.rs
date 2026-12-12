//! Making a poll: a question, two to twelve options added and taken away in place, one or
//! several answers allowed, and a time its answers stop if the person sets one. The author may
//! change the question shortly after asking; the options and the answers stay.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use buccanet_sdk::ChatMessage;
use gtk::glib;

use super::when::WhenPicker;
use crate::i18n::tr;
use crate::session::on_runtime;
use crate::ui::chat::Chat;
use crate::ui::plain_toast;

const OPTIONS_MIN: usize = 2;
const OPTIONS_MAX: usize = 12;
/// A deadline starts a day after the next full hour.
const DEADLINE_HOURS: i32 = 24;

struct Form {
    question: adw::EntryRow,
    options: gtk::ListBox,
    entries: RefCell<Vec<adw::EntryRow>>,
    multiple: adw::SwitchRow,
    closes: adw::SwitchRow,
    deadline: Rc<WhenPicker>,
    add: adw::ButtonRow,
    create: gtk::Button,
}

pub fn new_poll(chat: &Rc<Chat>) {
    let Some(room_id) = chat.composer.room() else { return };
    let start = super::event_form::next_hour();
    let form = Rc::new(Form {
        question: adw::EntryRow::builder().title(tr("Question")).build(),
        options: gtk::ListBox::builder().css_classes(["boxed-list"]).selection_mode(gtk::SelectionMode::None).build(),
        entries: RefCell::default(),
        multiple: adw::SwitchRow::builder().title(tr("Allow several answers")).build(),
        closes: adw::SwitchRow::builder().title(tr("Close at a set time")).build(),
        deadline: WhenPicker::new(&start.add_hours(DEADLINE_HOURS).unwrap_or(start)),
        add: adw::ButtonRow::builder().title(tr("Add an option")).start_icon_name("list-add-symbolic").build(),
        create: gtk::Button::builder().label(tr("Create")).sensitive(false).css_classes(["suggested-action"]).build(),
    });
    form.question.set_widget_name("poll-question");
    form.closes.set_widget_name("poll-closes");
    form.create.set_widget_name("poll-create");
    for _ in 0..OPTIONS_MIN {
        form.add_option();
    }
    let dialog = adw::Dialog::builder().title(tr("New poll")).content_width(600).content_height(620).child(&form.view()).build();
    form.wire();
    let (keeper, handler, handle) = (form.clone(), chat.clone(), dialog.clone());
    form.create.connect_clicked(move |_| {
        handle.close();
        send(&handler, room_id.clone(), &keeper);
    });
    dialog.present(Some(&chat.toasts));
    crate::ui::dialogs::focus_later(&form.question);
}

/// A new question for a poll of the person's, within the time the core allows.
pub fn edit_question(chat: &Rc<Chat>, message: &ChatMessage) {
    let Some(poll) = &message.poll else { return };
    let ask = adw::AlertDialog::new(Some(&tr("Edit poll")), Some(&tr("The options and the answers given stay.")));
    let (list, entry) = crate::ui::dialogs::entry_list(&tr("Question"), "poll-edit-question");
    entry.set_text(&poll.question);
    ask.set_extra_child(Some(&list));
    ask.add_responses(&[("cancel", &tr("Cancel")), ("save", &tr("Save"))]);
    ask.set_response_appearance("save", adw::ResponseAppearance::Suggested);
    ask.set_default_response(Some("save"));
    let (handler, room, id, before) = (chat.clone(), message.room_id.clone(), message.id.clone(), poll.question.clone());
    let field = entry.clone();
    ask.connect_response(Some("save"), move |_, _| {
        let question = entry.text().trim().to_string();
        if question.is_empty() || question == before {
            return;
        }
        let (room, id) = (room.clone(), id.clone());
        crate::ui::acting::apply(&handler, move |client| async move { client.edit_poll(&room, &id, &question).await });
    });
    ask.present(Some(&chat.toasts));
    crate::ui::dialogs::focus_later(&field);
}

impl Form {
    fn view(&self) -> adw::ToolbarView {
        let page = adw::PreferencesPage::new();
        let question = adw::PreferencesGroup::new();
        question.add(&self.question);
        question.add(&self.multiple);
        question.add(&self.closes);
        let deadline = adw::ActionRow::builder().title(tr("Closes at")).build();
        deadline.add_suffix(&self.deadline.widget);
        self.closes.bind_property("active", &deadline, "visible").sync_create().build();
        question.add(&deadline);
        page.add(&question);
        let options = adw::PreferencesGroup::builder().title(tr("Options")).build();
        // "Add" ends the list, so new options come in above it.
        self.options.append(&self.add);
        options.add(&self.options);
        page.add(&options);
        let header = adw::HeaderBar::new();
        header.pack_end(&self.create);
        let view = adw::ToolbarView::new();
        view.add_top_bar(&header);
        view.set_content(Some(&page));
        view
    }

    fn wire(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.add.connect_activated(move |_| {
            if let Some(form) = weak.upgrade() {
                form.add_option();
            }
        });
        let weak = Rc::downgrade(self);
        self.question.connect_changed(move |_| {
            if let Some(form) = weak.upgrade() {
                form.check();
            }
        });
    }

    fn add_option(self: &Rc<Self>) {
        let number = self.entries.borrow().len() + 1;
        let entry = adw::EntryRow::builder().title(format!("{} {number}", tr("Option"))).build();
        let remove = gtk::Button::builder()
            .icon_name("list-remove-symbolic")
            .tooltip_text(tr("Remove"))
            .valign(gtk::Align::Center)
            .css_classes(["flat"])
            .build();
        entry.add_suffix(&remove);
        let weak = Rc::downgrade(self);
        let row = entry.clone();
        remove.connect_clicked(move |_| {
            if let Some(form) = weak.upgrade() {
                form.remove_option(&row);
            }
        });
        let weak = Rc::downgrade(self);
        entry.connect_changed(move |_| {
            if let Some(form) = weak.upgrade() {
                form.check();
            }
        });
        self.options.insert(&entry, self.entries.borrow().len() as i32);
        self.entries.borrow_mut().push(entry.clone());
        self.check();
        entry.grab_focus();
    }

    fn remove_option(&self, row: &adw::EntryRow) {
        if self.entries.borrow().len() <= OPTIONS_MIN {
            return;
        }
        self.entries.borrow_mut().retain(|entry| entry != row);
        self.options.remove(row);
        for (index, entry) in self.entries.borrow().iter().enumerate() {
            entry.set_title(&format!("{} {}", tr("Option"), index + 1));
        }
        self.check();
    }

    fn texts(&self) -> Vec<String> {
        self.entries.borrow().iter().map(|entry| entry.text().trim().to_string()).filter(|text| !text.is_empty()).collect()
    }

    /// When answers stop, in milliseconds since the epoch, if the person set it.
    fn closes_at_ms(&self) -> Option<u64> {
        let local = self.closes.is_active().then(|| self.deadline.local()).flatten()?;
        u64::try_from(local.to_unix()).ok().map(|secs| secs * 1000)
    }

    /// Create needs a question and two options; "Add" stops at twelve.
    fn check(&self) {
        let count = self.entries.borrow().len();
        self.add.set_sensitive(count < OPTIONS_MAX);
        self.create.set_sensitive(!self.question.text().trim().is_empty() && self.texts().len() >= OPTIONS_MIN);
    }
}

/// The core refuses a deadline already past, and says so.
fn send(chat: &Rc<Chat>, room_id: String, form: &Form) {
    let (question, options, multiple) = (form.question.text().trim().to_string(), form.texts(), form.multiple.is_active());
    let closes_at_ms = form.closes_at_ms();
    let (chat, client) = (chat.clone(), chat.client.clone());
    glib::spawn_future_local(async move {
        let queued = on_runtime(async move { client.queue_poll_closing(&room_id, &question, options, multiple, closes_at_ms).await }).await;
        match queued {
            Ok(message) => chat.conversation.add(message),
            Err(error) => chat.toasts.add_toast(plain_toast(&crate::ui::failure_text(&error))),
        }
    });
}
