//! Buccanet for Linux. The SDK runs on a tokio runtime; GTK stays on its main thread and
//! receives SDK events through a channel.

mod session;
mod store;
mod ui;

use adw::prelude::*;

const APP_ID: &str = "chat.buccanet.Buccanet";

fn main() -> gtk::glib::ExitCode {
    let runtime = tokio::runtime::Runtime::new().expect("a tokio runtime");
    session::RUNTIME
        .set(runtime.handle().clone())
        .expect("runtime set once");
    let app = adw::Application::builder().application_id(APP_ID).build();
    app.connect_activate(|app| {
        gtk::Window::set_default_icon_name(APP_ID);
        ui::window::build(app)
    });
    app.run()
}
