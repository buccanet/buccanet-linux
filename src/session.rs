//! The device of this app: SDK client, host bridge and the calls the UI makes.

use std::future::Future;
use std::sync::{Arc, OnceLock};

use buccanet_sdk::{Client, ClientEvent, ClientHost, DeviceKind};

/// Where the app finds its relay; set `BUCCANET_RELAY` to point elsewhere.
pub fn relay_url() -> String {
    std::env::var("BUCCANET_RELAY").unwrap_or_else(|_| "http://127.0.0.1:8758".to_string())
}

/// SDK callbacks run on tokio threads: events go to the GTK side through a channel,
/// state goes to the Secret Service through one ordered save queue.
pub struct Host {
    events: async_channel::Sender<ClientEvent>,
    saves: async_channel::Sender<Vec<u8>>,
}

impl ClientHost for Host {
    fn on_event(&self, event: ClientEvent) {
        let _ = self.events.send_blocking(event);
    }

    fn save_state(&self, state: Vec<u8>) {
        if self.saves.try_send(state).is_err() {
            eprintln!("buccanet: the save queue is closed, the device state was not saved");
        }
    }
}

pub fn host(events: async_channel::Sender<ClientEvent>) -> Arc<Host> {
    let (saves, queue) = async_channel::unbounded();
    RUNTIME
        .get()
        .expect("runtime set in main")
        .spawn(save_in_order(queue));
    Arc::new(Host { events, saves })
}

/// The one task that writes the device state. Saves land in the order the SDK made them, and
/// a backlog is collapsed to its newest blob, so an older state never replaces a newer one.
async fn save_in_order(queue: async_channel::Receiver<Vec<u8>>) {
    while let Ok(mut state) = queue.recv().await {
        while let Ok(newer) = queue.try_recv() {
            state = newer;
        }
        crate::store::save(state).await;
    }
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
