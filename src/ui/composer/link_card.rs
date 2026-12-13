//! The preview of the first link being written, above the field: made after a short pause in
//! the background, replaced when the link changes, and taken away with its button for that link
//! while the link itself stays in the text. Only when the person allows previews.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;
use std::time::Duration;

use buccanet_sdk::LinkPreview;
use gtk::prelude::*;
use gtk::{gdk, glib};

use crate::i18n::tr;
use crate::session::on_runtime;
use crate::ui::links;

/// How long typing pauses before the page is fetched.
const PAUSE: Duration = Duration::from_millis(700);

pub struct LinkCard {
    pub widget: gtk::Revealer,
    picture: gtk::Picture,
    title: gtk::Label,
    site: gtk::Label,
    close: gtk::Button,
    /// The link followed now, and its preview once made.
    url: RefCell<Option<String>>,
    preview: RefCell<Option<LinkPreview>>,
    dismissed: RefCell<HashSet<String>>,
    pub allowed: Cell<bool>,
    pause: RefCell<Option<glib::SourceId>>,
}

/// The first web address of a text.
fn first_link(text: &str) -> Option<String> {
    links::find(text).into_iter().map(|link| link.href).find(|href| href.starts_with("https://") || href.starts_with("http://"))
}

impl LinkCard {
    pub fn new(allowed: bool) -> Rc<Self> {
        let picture = gtk::Picture::builder()
            .content_fit(gtk::ContentFit::Cover)
            .width_request(48)
            .height_request(48)
            .css_classes(["link-thumb"])
            .build();
        let title = gtk::Label::builder().xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["caption-heading"]).build();
        let site =
            gtk::Label::builder().xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["caption", "dim-label"]).build();
        let lines = gtk::Box::builder().orientation(gtk::Orientation::Vertical).hexpand(true).valign(gtk::Align::Center).build();
        lines.append(&title);
        lines.append(&site);
        let close = gtk::Button::builder()
            .icon_name("window-close-symbolic")
            .tooltip_text(tr("Send without the preview"))
            .valign(gtk::Align::Center)
            .css_classes(["flat", "circular", "hit-area"])
            .build();
        let card = gtk::Box::builder().css_classes(["composer-context", "link-card"]).build();
        // The picture asks for its image's size: the clamp holds it to a thumbnail.
        card.append(&adw::Clamp::builder().maximum_size(48).tightening_threshold(48).child(&picture).build());
        card.append(&lines);
        card.append(&close);
        let widget = gtk::Revealer::builder().transition_type(gtk::RevealerTransitionType::SlideUp).child(&card).build();
        widget.set_widget_name("link-card");
        let link_card = Rc::new(Self {
            widget,
            picture,
            title,
            site,
            close,
            url: RefCell::default(),
            preview: RefCell::default(),
            dismissed: RefCell::default(),
            allowed: Cell::new(allowed),
            pause: RefCell::default(),
        });
        let weak = Rc::downgrade(&link_card);
        link_card.close.connect_clicked(move |_| {
            if let Some(card) = weak.upgrade() {
                card.dismiss();
            }
        });
        link_card
    }

    /// Follows the text: a new first link is fetched after a pause, a gone one hides the card.
    pub fn follow(self: &Rc<Self>, text: &str) {
        let link = first_link(text).filter(|link| self.allowed.get() && !self.dismissed.borrow().contains(link));
        if link == *self.url.borrow() {
            return;
        }
        *self.url.borrow_mut() = link.clone();
        self.preview.replace(None);
        self.widget.set_reveal_child(false);
        if let Some(pending) = self.pause.take() {
            pending.remove();
        }
        let Some(link) = link else { return };
        let weak = Rc::downgrade(self);
        let source = glib::timeout_add_local_once(PAUSE, move || {
            let Some(card) = weak.upgrade() else { return };
            card.pause.replace(None);
            card.fetch(link);
        });
        self.pause.replace(Some(source));
    }

    fn fetch(self: &Rc<Self>, link: String) {
        let card = self.clone();
        glib::spawn_future_local(async move {
            let asked = link.clone();
            let fetched = on_runtime(async move { crate::ui::media::link_preview::fetch(&asked).await }).await;
            if card.url.borrow().as_deref() != Some(link.as_str()) {
                return;
            }
            if let Ok(preview) = fetched {
                card.show(&preview);
                card.preview.replace(Some(preview));
            }
        });
    }

    fn show(&self, preview: &LinkPreview) {
        self.title.set_label(preview.title.as_deref().unwrap_or(&preview.url));
        self.site.set_label(preview.description.as_deref().unwrap_or(&preview.url));
        let texture =
            (!preview.thumbnail.is_empty()).then(|| gdk::Texture::from_bytes(&glib::Bytes::from(&preview.thumbnail)).ok()).flatten();
        self.picture.set_visible(texture.is_some());
        self.picture.set_paintable(texture.as_ref());
        self.widget.set_reveal_child(true);
    }

    fn dismiss(&self) {
        if let Some(link) = self.url.borrow().clone() {
            self.dismissed.borrow_mut().insert(link);
        }
        self.preview.replace(None);
        self.widget.set_reveal_child(false);
    }

    /// The preview to send with `text`, when it is of the text's first link.
    pub fn take_for(&self, text: &str) -> Option<LinkPreview> {
        let preview = self.preview.take().filter(|preview| first_link(text).as_deref() == Some(preview.url.as_str()));
        self.url.replace(None);
        self.widget.set_reveal_child(false);
        preview
    }
}
