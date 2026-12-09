//! The device blob holds the MLS keys, so it lives in the Secret Service (GNOME Keyring, KWallet).
//! A device the relay forgot moves to an archive item, where nothing writes it back.

use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

const ATTRIBUTE: (&str, &str) = ("app", "chat.buccanet.device");
const ARCHIVE: (&str, &str) = ("app", "chat.buccanet.device.archive");
const ARCHIVED_AT: &str = "archived";
/// The archives kept, newest first, as the web and Apple apps do.
const ARCHIVES_KEPT: usize = 3;

/// A Secret Service answer. Its error is boxed: `oo7::Error` is large, and these calls are rare.
type KeyringResult<T> = Result<T, Box<oo7::Error>>;

async fn keyring() -> KeyringResult<oo7::Keyring> {
    Ok(oo7::Keyring::new().await?)
}

pub async fn load() -> Option<Vec<u8>> {
    let keyring = keyring().await.ok()?;
    let items = keyring.search_items(&HashMap::from([ATTRIBUTE])).await.ok()?;
    let item = items.first()?;
    item.secret().await.ok().map(|secret| secret.as_bytes().to_vec())
}

pub async fn save(state: Vec<u8>) {
    let Ok(keyring) = keyring().await else {
        eprintln!("buccanet: no Secret Service available, the device state was not saved");
        return;
    };
    if let Err(error) = keyring.create_item("Buccanet device", &HashMap::from([ATTRIBUTE]), state, true).await {
        eprintln!("buccanet: device state not saved: {error}");
    }
}

/// Moves the device blob to an archive item and keeps the newest archives only.
pub async fn archive() {
    let Ok(keyring) = keyring().await else {
        eprintln!("buccanet: no Secret Service available, the forgotten device was not set aside");
        return;
    };
    if let Err(error) = set_aside(&keyring).await {
        eprintln!("buccanet: the forgotten device was not set aside: {error}");
    }
    if let Err(error) = prune(&keyring).await {
        eprintln!("buccanet: older device archives were not removed: {error}");
    }
}

async fn set_aside(keyring: &oo7::Keyring) -> KeyringResult<()> {
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |elapsed| elapsed.as_millis()).to_string();
    for item in keyring.search_items(&HashMap::from([ATTRIBUTE])).await? {
        let secret = item.secret().await?;
        let attributes = HashMap::from([ARCHIVE, (ARCHIVED_AT, stamp.as_str())]);
        keyring.create_item("Buccanet device set aside", &attributes, secret.as_bytes().to_vec(), false).await?;
    }
    Ok(keyring.delete(&HashMap::from([ATTRIBUTE])).await?)
}

async fn prune(keyring: &oo7::Keyring) -> KeyringResult<()> {
    let mut archives = Vec::new();
    for item in keyring.search_items(&HashMap::from([ARCHIVE])).await? {
        let stamp = item.attributes().await?.get(ARCHIVED_AT).and_then(|stamp| stamp.parse::<u128>().ok()).unwrap_or(0);
        archives.push((stamp, item));
    }
    archives.sort_by_key(|(stamp, _)| std::cmp::Reverse(*stamp));
    for (_, item) in archives.into_iter().skip(ARCHIVES_KEPT) {
        item.delete().await?;
    }
    Ok(())
}
