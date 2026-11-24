//! The device of this app: SDK client, host bridge and the calls the UI makes.

use std::future::Future;
use std::sync::{Arc, OnceLock};

use buccanet_sdk::{Client, ClientEvent, ClientHost, DeviceKind};

/// Where the app finds its relay; set `BUCCANET_RELAY` to point elsewhere.
pub fn relay_url() -> String {
    std::env::var("BUCCANET_RELAY").unwrap_or_else(|_| "http://127.0.0.1:8758".to_string())
}

/// SDK callbacks run on tokio threads: events go to the GTK side through a channel,
/// state goes to the Secret Service.
pub struct Host {
    events: async_channel::Sender<ClientEvent>,
}

impl ClientHost for Host {
    fn on_event(&self, event: ClientEvent) {
        let _ = self.events.send_blocking(event);
    }

    fn save_state(&self, state: Vec<u8>) {
        RUNTIME
            .get()
            .expect("runtime set in main")
            .spawn(crate::store::save(state));
    }
}

pub fn host(events: async_channel::Sender<ClientEvent>) -> Arc<Host> {
    Arc::new(Host { events })
}

/// The tokio runtime the SDK runs on; set once in `main`.
pub static RUNTIME: OnceLock<tokio::runtime::Handle> = OnceLock::new();

/// Runs an SDK future on the tokio runtime and awaits it from the GTK main loop.
pub async fn on_runtime<F, T>(future: F) -> T
where
    F: Future<Output = T> + Send + 'static,
    T: Send + 'static,
{
    RUNTIME
        .get()
        .expect("runtime set in main")
        .spawn(future)
        .await
        .expect("SDK task panicked")
}

pub async fn restore(host: Arc<Host>) -> Option<Client> {
    let state = on_runtime(crate::store::load()).await?;
    Client::restore(&state, host).ok()
}

pub async fn register(name: String, host: Arc<Host>) -> Result<Client, String> {
    on_runtime(async move { Client::register(&relay_url(), &name, DeviceKind::Human, host).await })
        .await
        .map_err(|error| error.to_string())
}
