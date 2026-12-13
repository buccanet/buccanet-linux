//! A voice message in its bubble: play or pause, a waveform that fills as it plays and moves
//! the playback where the person clicks or drags, the length or the time played, and the speed.

use std::rc::Rc;

use buccanet_sdk::{AttachmentView, ChatMessage, TransferState};
use gtk::prelude::*;

use super::Watched;
use crate::i18n::tr;
use crate::ui::conversation::context::{RowContext, RowEvent};

const WAVEFORM_WIDTH: i32 = 180;
const WAVEFORM_HEIGHT: i32 = 32;
const BAR_GAP: f64 = 1.5;

pub fn voice_row(message: &ChatMessage, index: usize, attachment: &AttachmentView, context: &Rc<RowContext>) -> gtk::Box {
    let row = gtk::Box::builder().css_classes(["voice-row"]).build();
    let ready = attachment.state == TransferState::Ready;
    let play = gtk::Button::builder()
        .icon_name("media-playback-start-symbolic")
        .valign(gtk::Align::Center)
        .sensitive(ready)
        .css_classes(["circular", "voice-play", "hit-area"])
        .build();
    play.set_tooltip_text(Some(&tr("Play")));
    let (sink, shown) = (context.clone(), message.clone());
    play.connect_clicked(move |_| sink.emit(RowEvent::Voice { message: shown.clone(), index }));
    row.append(&play);
    let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).valign(gtk::Align::Center).build();
    let waveform = waveform(message, index, attachment, context);
    column.append(&waveform);
    let length_ms = attachment.duration_ms.unwrap_or(0);
    let line = gtk::Box::builder().css_classes(["voice-line"]).build();
    let time = gtk::Label::builder().hexpand(true).xalign(0.0).css_classes(["caption", "numeric"]).build();
    line.append(&time);
    let speed = gtk::Button::builder().tooltip_text(tr("Playback speed")).css_classes(["flat", "caption", "voice-speed"]).build();
    let sink = context.clone();
    speed.connect_clicked(move |_| sink.emit(RowEvent::Speed));
    line.append(&speed);
    column.append(&line);
    context.voice.watch(Watched {
        message_id: message.id.clone(),
        index,
        length_ms,
        waveform: waveform.downgrade(),
        play: play.downgrade(),
        time: time.downgrade(),
        speed: speed.downgrade(),
    });
    row.append(&column);
    if let Some(mark) = (!ready).then(|| crate::ui::conversation::ring(attachment.done, attachment.total)) {
        row.append(&mark);
    }
    row
}

/// Bars from the attachment's waveform; the part played in the accent colour.
fn waveform(message: &ChatMessage, index: usize, attachment: &AttachmentView, context: &Rc<RowContext>) -> gtk::DrawingArea {
    let area =
        gtk::DrawingArea::builder().content_width(WAVEFORM_WIDTH).content_height(WAVEFORM_HEIGHT).css_classes(["voice-waveform"]).build();
    let (bars, voice, id) = (attachment.waveform.clone(), context.voice.clone(), message.id.clone());
    area.set_draw_func(move |area, cairo, width, height| {
        let played = voice.of(&id, index).map_or(0.0, |playing| playing.fraction);
        let color = area.color();
        let count = bars.len().max(1);
        let step = f64::from(width) / count as f64;
        for (bar, level) in bars.iter().enumerate() {
            let tall = (f64::from(*level) / 255.0 * f64::from(height)).max(2.0);
            let x = bar as f64 * step;
            let alpha = if (x + step / 2.0) / f64::from(width) <= played { 1.0 } else { 0.35 };
            cairo.set_source_rgba(color.red().into(), color.green().into(), color.blue().into(), alpha);
            cairo.rectangle(x, (f64::from(height) - tall) / 2.0, (step - BAR_GAP).max(1.0), tall);
            let _ = cairo.fill();
        }
    });
    let drag = gtk::GestureDrag::new();
    let (sink, shown) = (context.clone(), message.clone());
    let seek = move |area: &gtk::DrawingArea, x: f64| {
        let fraction = (x / f64::from(area.width().max(1))).clamp(0.0, 1.0);
        sink.emit(RowEvent::Seek { message: shown.clone(), index, fraction });
    };
    let begin = seek.clone();
    drag.connect_drag_begin(move |gesture, x, _| {
        if let Some(area) = gesture.widget().and_downcast::<gtk::DrawingArea>() {
            begin(&area, x);
        }
    });
    drag.connect_drag_update(move |gesture, offset, _| {
        let (Some(area), Some((x, _))) = (gesture.widget().and_downcast::<gtk::DrawingArea>(), gesture.start_point()) else { return };
        seek(&area, x + offset);
    });
    area.add_controller(drag);
    area
}
