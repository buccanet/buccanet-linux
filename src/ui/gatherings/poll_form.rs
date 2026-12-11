//! Making a poll: a question, two to twelve options added and taken away in place, and one or
//! several answers allowed.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gtk::glib;

use crate::i18n::tr;
use crate::session::on_runtime;
use crate::ui::chat::Chat;
use crate::ui::plain_toast;

const OPTIONS_MIN: usize = 2;
const OPTIONS_MAX: usize = 12;

struct Form {
    question: adw::EntryRow,
    options: gtk::ListBox,
    entries: RefCell<Vec<adw::EntryRow>>,
    multiple: adw::SwitchRow,
    add: adw::ButtonRow,
    create: gtk::Button,
}

pub fn new_poll(chat: &Rc<Chat>) {
    let Some(room_id) = chat.composer.room() else { return };
    let form = Rc::new(Form {
        question: adw::EntryRow::builder().title(tr("Question")).build(),
        options: gtk::ListBox::builder().css_classes(["boxed-list"]).selection_mode(gtk::SelectionMode::None).build(),
        entries: RefCell::default(),
        multiple: adw::SwitchRow::builder().title(tr("Allow several answers")).build(),
        add: adw::ButtonRow::builder().title(tr("Add an option")).start_icon_name("list-add-symbolic").build(),
        create: gtk::Button::builder().label(tr("Create")).sensitive(false).css_classes(["suggested-action"]).build(),
    });
    form.question.set_widget_name("poll-question");
    form.create.set_widget_name("poll-create");
    for _ in 0..OPTIONS_MIN {
        form.add_option();
    }
    let page = adw::PreferencesPage::new();
    let question = adw::PreferencesGroup::new();
    question.add(&form.question);
    question.add(&form.multiple);
    page.add(&question);
    let options = adw::PreferencesGroup::builder().title(tr("Options")).build();
    // "Add" ends the list, so new options come in above it.
    form.options.append(&form.add);
    options.add(&form.options);
    page.add(&options);
    let header = adw::HeaderBar::new();
    header.pack_end(&form.create);
    let view = adw::ToolbarView::new();
    view.add_top_bar(&header);
    view.set_content(Some(&page));
    let dialog = adw::Dialog::builder().title(tr("New poll")).content_width(440).content_height(560).child(&view).build();
    let weak = Rc::downgrade(&form);
    form.add.connect_activated(move |_| {
        if let Some(form) = weak.upgrade() {
            form.add_option();
        }
    });
    let weak = Rc::downgrade(&form);
    form.question.connect_changed(move |_| {
        if let Some(form) = weak.upgrade() {
            form.check();
        }
    });
    let (keeper, handler, handle) = (form.clone(), chat.clone(), dialog.clone());
    form.create.connect_clicked(move |_| {
        handle.close();
        send(&handler, room_id.clone(), &keeper);
    });
    dialog.present(Some(&chat.toasts));
    crate::ui::dialogs::focus_later(&form.question);
}

impl Form {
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

    /// Create needs a question and two options; "Add" stops at twelve.
    fn check(&self) {
        let count = self.entries.borrow().len();
        self.add.set_sensitive(count < OPTIONS_MAX);
        self.create.set_sensitive(!self.question.text().trim().is_empty() && self.texts().len() >= OPTIONS_MIN);
    }
}

fn send(chat: &Rc<Chat>, room_id: String, form: &Form) {
    let (question, options, multiple) = (form.question.text().trim().to_string(), form.texts(), form.multiple.is_active());
    let (chat, client) = (chat.clone(), chat.client.clone());
    glib::spawn_future_local(async move {
        match on_runtime(async move { client.queue_poll(&room_id, &question, options, multiple).await }).await {
            Ok(message) => chat.conversation.add(message),
            Err(error) => chat.toasts.add_toast(plain_toast(&crate::ui::failure_text(&error))),
        }
    });
}
