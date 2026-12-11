//! Attachments inside a bubble. Photos and videos keep their shape before any byte arrives and
//! show the thumbnail, then the picture; several make a grid with "+N" on the last tile; a video
//! shows its length and a play mark; a file its icon, name and size; a voice message its
//! waveform. A ring follows a transfer, and a failed upload offers Retry.

use std::f64::consts::PI;
use std::rc::Rc;

use buccanet_sdk::{AttachmentKind, AttachmentView, ChatMessage, TransferState};
use gtk::glib;
use gtk::prelude::*;

use super::context::{RowContext, RowEvent};
use crate::i18n::tr;
use crate::ui::media::voice;

/// The width of a single photo or video, and the tallest and shortest it may stand.
const SINGLE_WIDTH: i32 = 280;
const SINGLE_HEIGHT_MAX: i32 = 360;
const SINGLE_HEIGHT_MIN: i32 = 120;
/// A tile of a grid of several, and the most tiles shown.
const TILE: i32 = 138;
const TILES_SHOWN: usize = 4;
const RING_SIZE: i32 = 40;

fn visual(attachment: &AttachmentView) -> bool {
    matches!(attachment.kind, AttachmentKind::Image | AttachmentKind::Video)
}

/// Every attachment of the message, photos and videos first as one grid.
pub fn attachments(message: &ChatMessage, context: &Rc<RowContext>) -> gtk::Box {
    let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).css_classes(["attachments"]).build();
    let visuals: Vec<(usize, &AttachmentView)> =
        message.attachments.iter().enumerate().filter(|(_, attachment)| visual(attachment)).collect();
    if !visuals.is_empty() {
        column.append(&grid(message, &visuals, context));
    }
    for (index, attachment) in message.attachments.iter().enumerate().filter(|(_, attachment)| !visual(attachment)) {
        let piece: gtk::Widget = match attachment.kind {
            AttachmentKind::Voice | AttachmentKind::Audio => voice::bubble::voice_row(message, index, attachment, context).upcast(),
            _ => file_row(message, index, attachment, context).upcast(),
        };
        column.append(&piece);
    }
    column
}

fn grid(message: &ChatMessage, visuals: &[(usize, &AttachmentView)], context: &Rc<RowContext>) -> gtk::Widget {
    if let [(index, attachment)] = visuals {
        let (width, height) = single_size(attachment);
        return tile(message, *index, attachment, (width, height), None, context).upcast();
    }
    let grid = gtk::Grid::builder().row_spacing(2).column_spacing(2).css_classes(["media-grid"]).build();
    let hidden = visuals.len().saturating_sub(TILES_SHOWN);
    for (place, (index, attachment)) in visuals.iter().take(TILES_SHOWN).enumerate() {
        let more = (place == TILES_SHOWN - 1 && hidden > 0).then_some(hidden + 1);
        grid.attach(&tile(message, *index, attachment, (TILE, TILE), more, context), (place % 2) as i32, (place / 2) as i32, 1, 1);
    }
    grid.upcast()
}

/// The size a single photo or video takes, from its own proportions.
pub fn single_size(attachment: &AttachmentView) -> (i32, i32) {
    let (width, height) = (attachment.width.unwrap_or(4).max(1) as f64, attachment.height.unwrap_or(3).max(1) as f64);
    let tall = (SINGLE_WIDTH as f64 * height / width).round() as i32;
    (SINGLE_WIDTH, tall.clamp(SINGLE_HEIGHT_MIN, SINGLE_HEIGHT_MAX))
}

fn tile(
    message: &ChatMessage,
    index: usize,
    attachment: &AttachmentView,
    size: (i32, i32),
    more: Option<usize>,
    context: &Rc<RowContext>,
) -> gtk::Overlay {
    let picture =
        gtk::Picture::builder().content_fit(gtk::ContentFit::Cover).can_shrink(true).width_request(size.0).height_request(size.1).build();
    context.media.show(&context.client, &picture, &attachment.id, attachment.state == TransferState::Ready);
    // A picture asks for its image's size: the clamps hold it to the tile's.
    let narrow = adw::Clamp::builder()
        .orientation(gtk::Orientation::Horizontal)
        .maximum_size(size.0)
        .tightening_threshold(size.0)
        .child(&picture)
        .build();
    let short = adw::Clamp::builder()
        .orientation(gtk::Orientation::Vertical)
        .maximum_size(size.1)
        .tightening_threshold(size.1)
        .child(&narrow)
        .build();
    let overlay = gtk::Overlay::builder().child(&short).overflow(gtk::Overflow::Hidden).css_classes(["media-tile"]).build();
    if attachment.kind == AttachmentKind::Video {
        overlay.add_overlay(
            &gtk::Image::builder()
                .icon_name("media-playback-start-symbolic")
                .halign(gtk::Align::Center)
                .valign(gtk::Align::Center)
                .css_classes(["osd", "play-mark"])
                .build(),
        );
        let length = duration(attachment.duration_ms.unwrap_or(0));
        overlay.add_overlay(
            &gtk::Label::builder()
                .label(length)
                .halign(gtk::Align::Start)
                .valign(gtk::Align::End)
                .css_classes(["osd", "caption", "numeric", "media-length"])
                .build(),
        );
    }
    if let Some(count) = more {
        overlay.add_overlay(
            &gtk::Label::builder().label(format!("+{count}")).css_classes(["title-1", "media-more"]).hexpand(true).vexpand(true).build(),
        );
    }
    if let Some(state) = transfer_mark(message, attachment, context) {
        overlay.add_overlay(&state);
    }
    let open = gtk::GestureClick::new();
    let (context, shown) = (context.clone(), message.clone());
    open.connect_released(move |_, _, _, _| context.emit(RowEvent::Media { message: shown.clone(), index }));
    overlay.add_controller(open);
    overlay
}

/// A ring while bytes travel; on the person's upload a tap on it stops the upload, and a
/// stopped or failed upload offers Resume.
fn transfer_mark(message: &ChatMessage, attachment: &AttachmentView, context: &Rc<RowContext>) -> Option<gtk::Widget> {
    let (event, label): (fn(ChatMessage, String) -> RowEvent, String) = match attachment.state {
        TransferState::Uploading if message.own => {
            (|message, attachment_id| RowEvent::CancelUpload { message, attachment_id }, String::new())
        }
        TransferState::Uploading | TransferState::Downloading => return Some(ring(attachment.done, attachment.total).upcast()),
        TransferState::Failed if message.own => (|message, attachment_id| RowEvent::ResumeUpload { message, attachment_id }, tr("Resume")),
        TransferState::Failed => {
            let mark = gtk::Image::builder()
                .icon_name("dialog-warning-symbolic")
                .tooltip_text(tr("Not received"))
                .halign(gtk::Align::Center)
                .valign(gtk::Align::Center)
                .css_classes(["osd"])
                .build();
            return Some(mark.upcast());
        }
        TransferState::Ready => return None,
    };
    let button = gtk::Button::builder()
        .halign(gtk::Align::Center)
        .valign(gtk::Align::Center)
        .css_classes(["osd", "pill", "transfer-button"])
        .build();
    if label.is_empty() {
        button.set_child(Some(&ring(attachment.done, attachment.total)));
        button.set_tooltip_text(Some(&tr("Stop sending")));
    } else {
        button.set_label(&label);
    }
    let (context, message, attachment_id) = (context.clone(), message.clone(), attachment.id.clone());
    button.connect_clicked(move |_| context.emit(event(message.clone(), attachment_id.clone())));
    Some(button.upcast())
}

/// A ring that fills as chunks travel.
pub fn ring(done: u32, total: u32) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::builder()
        .content_width(RING_SIZE)
        .content_height(RING_SIZE)
        .halign(gtk::Align::Center)
        .valign(gtk::Align::Center)
        .css_classes(["transfer-ring"])
        .build();
    let share = if total == 0 { 0.0 } else { f64::from(done) / f64::from(total) };
    area.set_tooltip_text(Some(&format!("{} %", (share * 100.0).round())));
    area.set_draw_func(move |area, cairo, width, height| {
        let (x, y, radius) = (f64::from(width) / 2.0, f64::from(height) / 2.0, f64::from(width.min(height)) / 2.0 - 3.0);
        cairo.set_source_rgba(0.0, 0.0, 0.0, 0.45);
        cairo.arc(x, y, radius + 3.0, 0.0, 2.0 * PI);
        let _ = cairo.fill();
        let color = area.color();
        cairo.set_source_rgba(color.red().into(), color.green().into(), color.blue().into(), 1.0);
        cairo.set_line_width(3.0);
        cairo.arc(x, y, radius - 1.0, -PI / 2.0, -PI / 2.0 + 2.0 * PI * share.max(0.02));
        let _ = cairo.stroke();
    });
    area
}

fn file_row(message: &ChatMessage, index: usize, attachment: &AttachmentView, context: &Rc<RowContext>) -> gtk::Box {
    let row = gtk::Box::builder().css_classes(["file-row"]).build();
    let icon = gtk::gio::content_type_get_symbolic_icon(
        &gtk::gio::content_type_from_mime_type(&attachment.mime).unwrap_or_else(|| "application/octet-stream".into()),
    );
    row.append(&gtk::Image::builder().gicon(&icon).pixel_size(32).build());
    let lines = gtk::Box::builder().orientation(gtk::Orientation::Vertical).hexpand(true).valign(gtk::Align::Center).build();
    let name = attachment.name.clone().unwrap_or_else(|| tr("File"));
    lines.append(
        &gtk::Label::builder()
            .label(name)
            .xalign(0.0)
            .ellipsize(gtk::pango::EllipsizeMode::Middle)
            .max_width_chars(28)
            .css_classes(["heading"])
            .build(),
    );
    lines
        .append(&gtk::Label::builder().label(glib::format_size(attachment.size)).xalign(0.0).css_classes(["caption", "dim-label"]).build());
    row.append(&lines);
    match transfer_mark(message, attachment, context) {
        Some(mark) => row.append(&mark),
        None => {
            let save = gtk::Button::builder()
                .icon_name("document-save-symbolic")
                .tooltip_text(tr("Save"))
                .valign(gtk::Align::Center)
                .css_classes(["flat", "circular"])
                .build();
            let (context, message) = (context.clone(), message.clone());
            save.connect_clicked(move |_| context.emit(RowEvent::File { message: message.clone(), index }));
            row.append(&save);
        }
    }
    row
}

/// A length as minutes and seconds.
pub fn duration(ms: u64) -> String {
    let seconds = ms / 1000;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(width: u32, height: u32) -> AttachmentView {
        serde_json::from_value(serde_json::json!({
            "id": "a", "kind": "image", "mime": "image/jpeg", "size": 1, "width": width, "height": height,
            "state": "ready", "done": 1, "total": 1
        }))
        .expect("an attachment")
    }

    #[test]
    fn a_single_picture_keeps_its_shape_within_bounds() {
        assert_eq!(single_size(&view(400, 300)), (280, 210));
        assert_eq!(single_size(&view(100, 1000)), (280, SINGLE_HEIGHT_MAX));
        assert_eq!(single_size(&view(1000, 100)), (280, SINGLE_HEIGHT_MIN));
    }

    #[test]
    fn lengths_read_as_minutes_and_seconds() {
        assert_eq!(duration(65_400), "1:05");
        assert_eq!(duration(0), "0:00");
    }
}
