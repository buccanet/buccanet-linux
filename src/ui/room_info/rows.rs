//! The rows that set a room's rules and the picker of its photo, shared by the room's details and
//! the steps that create a group.

use adw::prelude::*;

use crate::i18n::tr;
use crate::ui::notes;

/// How long messages last: off, a day, a week, ninety days.
const DISAPPEARING: [u32; 4] = [0, 86_400, 7 * 86_400, 90 * 86_400];

/// A row offering one of `names`.
pub fn choice(title: &str, names: &[String], selected: usize) -> adw::ComboRow {
    let model = gtk::StringList::new(&names.iter().map(String::as_str).collect::<Vec<_>>());
    adw::ComboRow::builder().title(title).model(&model).selected(selected as u32).build()
}

/// Who can send messages: everyone, or only admins when `admins_only`.
pub fn writers_row(admins_only: bool) -> adw::ComboRow {
    let row = choice(&tr("Who can send messages"), &[tr("Everyone"), tr("Only admins")], usize::from(admins_only));
    row.set_widget_name("admins-only");
    row
}

pub fn admins_only_of(row: &adw::ComboRow) -> bool {
    row.selected() == 1
}

/// How long messages last, showing `secs` chosen.
pub fn disappearing_row(secs: u32) -> adw::ComboRow {
    let lengths: Vec<String> = DISAPPEARING.iter().map(|secs| if *secs == 0 { tr("Off") } else { notes::duration(*secs) }).collect();
    let at = DISAPPEARING.iter().position(|offered| *offered == secs).unwrap_or(0);
    let row = choice(&tr("Disappearing messages"), &lengths, at);
    row.set_widget_name("disappearing");
    row
}

pub fn disappearing_of(row: &adw::ComboRow) -> u32 {
    DISAPPEARING[row.selected() as usize]
}

pub fn history_row(on: bool) -> adw::SwitchRow {
    let row = adw::SwitchRow::builder().title(tr("New members receive earlier messages")).active(on).build();
    row.set_widget_name("share-history");
    row
}

/// A picture chosen by the person, cropped to its middle square and made small enough for a room's
/// photo. None when the person cancels; the reason when the picture cannot be used.
pub async fn pick_photo(parent: Option<&gtk::Window>) -> Option<Result<Vec<u8>, String>> {
    let filter = gtk::FileFilter::new();
    filter.add_mime_type("image/*");
    let filters = gtk::gio::ListStore::new::<gtk::FileFilter>();
    filters.append(&filter);
    let dialog = gtk::FileDialog::builder().title(tr("Choose a photo")).filters(&filters).modal(true).build();
    let file = dialog.open_future(parent).await.ok()?;
    let bytes = match file.load_contents_future().await {
        Ok((bytes, _)) => bytes.to_vec(),
        Err(error) => return Some(Err(error.to_string())),
    };
    let squared = crate::session::on_runtime(async move {
        tokio::task::spawn_blocking(move || crate::ui::media::prepare::square_photo(&bytes))
            .await
            .unwrap_or_else(|error| Err(error.to_string()))
    })
    .await;
    Some(squared)
}
