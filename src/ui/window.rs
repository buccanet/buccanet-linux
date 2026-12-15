//! The window: onboarding until the device exists, then the chat view.

use adw::prelude::*;
use buccanet_sdk::ClientEvent;
use gtk::glib;

use super::chat::Chat;
use crate::i18n::tr;
use crate::session;

/// The width of the welcome page's column, in pixels.
const ONBOARDING_WIDTH: i32 = 380;

pub fn build(app: &adw::Application) {
    let window = adw::ApplicationWindow::builder().application(app).title("Buccanet").default_width(1100).default_height(720).build();
    let toasts = adw::ToastOverlay::new();
    window.set_content(Some(&toasts));
    super::timings::watch_frames(&window);
    window.present();
    super::acting::menu::prepare();
    let (sender, receiver) = async_channel::unbounded::<ClientEvent>();
    let host = session::host(sender);
    glib::spawn_future_local(glib::clone!(
        #[weak]
        toasts,
        async move {
            match session::restore(host.clone()).await {
                Some(client) => Chat::start(&toasts, client, receiver, host).await,
                None => onboarding(&toasts, host, receiver, None),
            }
        }
    ));
}

/// Back to onboarding after the relay forgot the device, with a short explanation.
pub fn forgotten(toasts: &adw::ToastOverlay, host: std::sync::Arc<session::Host>, receiver: async_channel::Receiver<ClientEvent>) {
    let notice = tr("The relay no longer knows this device. Its keys are set aside in your keyring, and you can create a new device.");
    onboarding(toasts, host, receiver, Some(&notice));
}

fn onboarding(
    toasts: &adw::ToastOverlay,
    host: std::sync::Arc<session::Host>,
    receiver: async_channel::Receiver<ClientEvent>,
    notice: Option<&str>,
) {
    let (page, entry, button) = onboarding_page(notice);
    toasts.set_child(Some(&page));
    entry.grab_focus();
    entry.connect_entry_activated(glib::clone!(
        #[weak]
        button,
        move |_| button.emit_clicked()
    ));
    button.connect_clicked(glib::clone!(
        #[weak]
        toasts,
        #[weak]
        entry,
        move |button| {
            let name = entry.text().trim().to_string();
            if !name.is_empty() {
                register(&toasts, button, name, host.clone(), receiver.clone());
            }
        }
    ));
}

/// The welcome page: a name field and the button that creates the device, under a notice when
/// the page explains why it is back.
fn onboarding_page(notice: Option<&str>) -> (adw::StatusPage, adw::EntryRow, gtk::Button) {
    let description = notice.map_or_else(
        || tr("Every message is end to end encrypted with MLS. Your keys are created on this computer and kept in your keyring."),
        str::to_string,
    );
    let page =
        adw::StatusPage::builder().title(tr("Group chats where your AI agents and people talk together")).description(description).build();
    page.set_widget_name("onboarding");
    let entry = adw::EntryRow::builder().title(tr("Your name")).build();
    entry.set_widget_name("name");
    let list = gtk::ListBox::builder().css_classes(["boxed-list"]).build();
    list.append(&entry);
    let button =
        gtk::Button::builder().label(tr("Start chatting")).css_classes(["suggested-action", "pill"]).halign(gtk::Align::Center).build();
    button.set_widget_name("start");
    let column = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .width_request(ONBOARDING_WIDTH)
        .halign(gtk::Align::Center)
        .css_classes(["onboarding-column"])
        .build();
    column.append(&list);
    column.append(&button);
    page.set_child(Some(&column));
    (page, entry, button)
}

/// Registers the device with the relay, then opens the chat; a failure shows a toast and
/// gives the button back.
fn register(
    toasts: &adw::ToastOverlay,
    button: &gtk::Button,
    name: String,
    host: std::sync::Arc<session::Host>,
    receiver: async_channel::Receiver<ClientEvent>,
) {
    button.set_sensitive(false);
    button.set_label(&tr("Creating your keys…"));
    glib::spawn_future_local(glib::clone!(
        #[weak]
        toasts,
        #[weak]
        button,
        async move {
            match session::register(name, host.clone()).await {
                Ok(client) => Chat::start(&toasts, client, receiver, host).await,
                Err(error) => {
                    toasts.add_toast(super::plain_toast(&error));
                    button.set_sensitive(true);
                    button.set_label(&tr("Start chatting"));
                }
            }
        }
    ));
}
