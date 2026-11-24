//! The device blob holds the MLS keys, so it lives in the Secret Service (GNOME Keyring, KWallet).

use std::collections::HashMap;

const ATTRIBUTE: (&str, &str) = ("app", "chat.buccanet.device");

async fn keyring() -> oo7::Result<oo7::Keyring> {
    oo7::Keyring::new().await
}

pub async fn load() -> Option<Vec<u8>> {
    let keyring = keyring().await.ok()?;
    let items = keyring
        .search_items(&HashMap::from([ATTRIBUTE]))
        .await
        .ok()?;
    let item = items.first()?;
    item.secret()
        .await
        .ok()
        .map(|secret| secret.as_bytes().to_vec())
}

pub async fn save(state: Vec<u8>) {
    let Ok(keyring) = keyring().await else {
        eprintln!("buccanet: no Secret Service available, the device state was not saved");
        return;
    };
    if let Err(error) = keyring
        .create_item("Buccanet device", &HashMap::from([ATTRIBUTE]), state, true)
        .await
    {
        eprintln!("buccanet: device state not saved: {error}");
    }
}
