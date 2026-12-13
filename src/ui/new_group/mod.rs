//! Creating a group in three steps inside one dialog: who joins, what the group is called and
//! shows, then how it runs. Back keeps every choice, since each step keeps its widgets. Create
//! hands everything to the core at once, which checks it all before the room exists.

mod about;
mod people;
mod rules;

use std::collections::HashSet;
use std::rc::Rc;

use adw::prelude::*;
use buccanet_sdk::GroupDraft;
use gtk::glib;

use self::about::AboutStep;
use self::people::PeopleStep;
use self::rules::RulesStep;
use crate::i18n::tr;
use crate::session::on_runtime;
use crate::ui::chat::Chat;
use crate::ui::{failure_text, plain_toast};

const SHEET_WIDTH: i32 = 520;
const SHEET_HEIGHT: i32 = 640;

struct Flow {
    chat: Rc<Chat>,
    dialog: adw::Dialog,
    toasts: adw::ToastOverlay,
    pages: adw::NavigationView,
    people: Rc<PeopleStep>,
    about: Rc<AboutStep>,
    rules: RulesStep,
    create: gtk::Button,
}

/// Opens the steps with the persons the group can invite.
pub fn open(chat: &Rc<Chat>) {
    let (chat, client) = (chat.clone(), chat.client.clone());
    glib::spawn_future_local(async move {
        let (contacts, blocked) = on_runtime(async move { (client.contacts().await, client.blocked().await) }).await;
        let blocked: HashSet<String> = blocked.into_iter().map(|person| person.person_id).collect();
        let people = people::candidates(&contacts, &chat.rooms.borrow(), &blocked);
        show(&chat, people);
    });
}

fn show(chat: &Rc<Chat>, people: Vec<people::Person>) {
    let toasts = adw::ToastOverlay::new();
    let flow = Rc::new(Flow {
        chat: chat.clone(),
        dialog: adw::Dialog::builder().title(tr("New group")).content_width(SHEET_WIDTH).content_height(SHEET_HEIGHT).build(),
        people: PeopleStep::new(people),
        about: AboutStep::new(&toasts),
        rules: RulesStep::new(),
        toasts,
        pages: adw::NavigationView::new(),
        create: gtk::Button::builder().label(tr("Create")).css_classes(["suggested-action"]).build(),
    });
    flow.layout();
    flow.toasts.set_child(Some(&flow.pages));
    flow.dialog.set_child(Some(&flow.toasts));
    let keeper = std::cell::RefCell::new(Some(flow.clone()));
    flow.dialog.connect_closed(move |_| {
        keeper.take();
    });
    flow.dialog.present(Some(&chat.toasts));
}

impl Flow {
    fn layout(self: &Rc<Self>) {
        let to_about = next_button("group-next-people");
        let to_rules = next_button("group-next-about");
        to_rules.set_sensitive(false);
        let scrolled =
            gtk::ScrolledWindow::builder().vexpand(true).child(&adw::Clamp::builder().child(&self.people.widget).build()).build();
        self.pages.add(&page("people", &tr("Add people"), &scrolled, &to_about));
        let about = page("about", &tr("Name the group"), &self.about.widget, &to_rules);
        // Typing goes to the name as soon as the step shows.
        let name = self.about.name.clone();
        about.connect_shown(move |_| {
            name.grab_focus();
        });
        self.pages.add(&about);
        self.pages.add(&page("rules", &tr("Group settings"), &self.rules.widget, &self.create));
        self.create.set_widget_name("group-create");
        let pages = self.pages.clone();
        to_about.connect_clicked(move |_| pages.push_by_tag("about"));
        let (pages, name) = (self.pages.clone(), self.about.name.clone());
        to_rules.connect_clicked(move |_| pages.push_by_tag("rules"));
        let next = to_rules.clone();
        name.connect_changed(move |entry| next.set_sensitive(!entry.text().trim().is_empty()));
        let weak = Rc::downgrade(self);
        self.create.connect_clicked(move |_| {
            if let Some(flow) = weak.upgrade() {
                flow.create_group();
            }
        });
    }

    fn draft(&self) -> GroupDraft {
        GroupDraft {
            title: self.about.title(),
            description: self.about.description(),
            photo: self.about.photo(),
            policy: self.rules.policy(),
            settings: self.rules.settings(),
            persons: self.people.chosen(),
        }
    }

    /// The core checks the whole draft first: a refusal leaves the steps as they are.
    fn create_group(self: &Rc<Self>) {
        let busy = crate::ui::busy::Busy::start(&self.create);
        let (flow, client, draft) = (self.clone(), self.chat.client.clone(), self.draft());
        glib::spawn_future_local(async move {
            match on_runtime(async move { client.create_group(draft).await }).await {
                Ok(room) => {
                    flow.dialog.close();
                    flow.chat.refresh_rooms().await;
                    flow.chat.open_room(&room.room_id, true);
                }
                Err(error) => {
                    flow.toasts.add_toast(plain_toast(&failure_text(&error)));
                    drop(busy);
                }
            }
        });
    }
}

fn next_button(name: &str) -> gtk::Button {
    let next = gtk::Button::builder().label(tr("Next")).css_classes(["suggested-action"]).build();
    next.set_widget_name(name);
    next
}

/// A step with its title, the header's back button, and the button that goes on.
fn page(tag: &str, title: &str, content: &impl IsA<gtk::Widget>, onward: &gtk::Button) -> adw::NavigationPage {
    let header = adw::HeaderBar::new();
    header.pack_end(onward);
    let view = adw::ToolbarView::new();
    view.add_top_bar(&header);
    view.set_content(Some(content));
    adw::NavigationPage::builder().tag(tag).title(title).child(&view).build()
}
