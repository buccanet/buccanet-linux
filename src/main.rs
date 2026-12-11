//! Buccanet for Linux. The SDK runs on a tokio runtime; GTK stays on its main thread and
//! receives SDK events through a channel.

mod i18n;
mod session;
mod store;
mod ui;

use adw::prelude::*;

const APP_ID: &str = "chat.buccanet.Buccanet";

fn main() -> gtk::glib::ExitCode {
    i18n::init();
    // Voice, video and their previews run through GStreamer.
    if let Err(error) = gst::init() {
        eprintln!("buccanet: GStreamer is unavailable, voice and video will not work: {error}");
    }
    // The stylesheet and symbolic icons: libadwaita and GTK find them under the app's base path.
    gtk::gio::resources_register_include!("buccanet.gresource").expect("the bundled resources");
    let runtime = tokio::runtime::Runtime::new().expect("a tokio runtime");
    session::RUNTIME.set(runtime.handle().clone()).expect("runtime set once");
    let app = adw::Application::builder().application_id(APP_ID).build();
    app.connect_activate(|app| {
        gtk::Window::set_default_icon_name(APP_ID);
        ui::window::build(app)
    });
    app.run()
}
