//! Step 2: the group's name, photo and description. The photo is cropped to its middle square and
//! made small enough for the core, under 64 KB.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gtk::glib;

use crate::i18n::tr;
use crate::ui::plain_toast;
use crate::ui::room_info::rows::pick_photo;

const PHOTO_SIZE: i32 = 96;

pub struct AboutStep {
    pub widget: adw::PreferencesPage,
    pub name: adw::EntryRow,
    description: adw::EntryRow,
    avatar: adw::Avatar,
    remove: gtk::Button,
    photo: RefCell<Vec<u8>>,
    toasts: adw::ToastOverlay,
}

impl AboutStep {
    pub fn new(toasts: &adw::ToastOverlay) -> Rc<Self> {
        let step = Rc::new(Self {
            widget: adw::PreferencesPage::new(),
            name: adw::EntryRow::builder().title(tr("Name")).build(),
            description: adw::EntryRow::builder().title(tr("Description")).build(),
            avatar: adw::Avatar::builder().size(PHOTO_SIZE).show_initials(true).halign(gtk::Align::Center).build(),
            remove: gtk::Button::builder()
                .label(tr("Remove photo"))
                .halign(gtk::Align::Center)
                .visible(false)
                .css_classes(["flat"])
                .build(),
            photo: RefCell::default(),
            toasts: toasts.clone(),
        });
        step.name.set_widget_name("group-name");
        step.description.set_widget_name("group-description");
        step.layout();
        step
    }

    pub fn title(&self) -> String {
        self.name.text().trim().to_string()
    }

    pub fn description(&self) -> Option<String> {
        Some(self.description.text().trim().to_string()).filter(|text| !text.is_empty())
    }

    pub fn photo(&self) -> Vec<u8> {
        self.photo.borrow().clone()
    }

    fn layout(self: &Rc<Self>) {
        let choose = gtk::Button::builder().label(tr("Choose photo…")).halign(gtk::Align::Center).css_classes(["pill"]).build();
        choose.set_widget_name("group-photo");
        let weak = Rc::downgrade(self);
        choose.connect_clicked(move |button| {
            if let Some(step) = weak.upgrade() {
                step.choose(button.root().and_downcast::<gtk::Window>());
            }
        });
        let weak = Rc::downgrade(self);
        self.remove.connect_clicked(move |_| {
            if let Some(step) = weak.upgrade() {
                step.show_photo(Vec::new());
            }
        });
        let avatar = self.avatar.clone();
        self.name.connect_changed(move |entry| avatar.set_text(Some(&entry.text())));
        let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).css_classes(["member-identity"]).build();
        column.append(&self.avatar);
        column.append(&choose);
        column.append(&self.remove);
        let photo = adw::PreferencesGroup::new();
        photo.add(&column);
        let identity = adw::PreferencesGroup::new();
        identity.add(&self.name);
        identity.add(&self.description);
        self.widget.add(&photo);
        self.widget.add(&identity);
    }

    fn choose(self: &Rc<Self>, parent: Option<gtk::Window>) {
        let step = self.clone();
        glib::spawn_future_local(async move {
            match pick_photo(parent.as_ref()).await {
                Some(Ok(photo)) => step.show_photo(photo),
                Some(Err(reason)) => step.toasts.add_toast(plain_toast(&reason)),
                None => {}
            }
        });
    }

    fn show_photo(&self, photo: Vec<u8>) {
        let texture = gtk::gdk::Texture::from_bytes(&glib::Bytes::from(&photo)).ok();
        self.avatar.set_custom_image(texture.as_ref());
        self.remove.set_visible(texture.is_some());
        *self.photo.borrow_mut() = photo;
    }
}
