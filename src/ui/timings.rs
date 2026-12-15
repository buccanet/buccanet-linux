//! How long the paths the person waits on take, written to standard error when the
//! `BUCCANET_TIMINGS` environment variable is set, to check the budgets: local feedback under
//! 50 ms, an optimistic message under 100 ms, a held conversation open under 250 ms, and every
//! frame, its layout and paint, under 100 ms. A frame reads with the time it took and the
//! processor time the main thread spent on it, which a busy machine does not inflate.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::OnceLock;
use std::time::Instant;

use gtk::prelude::*;

/// Frames quicker than this are not written down, so the log holds the ones worth reading.
const FRAME_NOTED_MS: f64 = 8.0;

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("BUCCANET_TIMINGS").is_some())
}

pub fn report(what: &str, started: Instant) {
    if on() {
        eprintln!("buccanet timing: {what} {:.1} ms", started.elapsed().as_secs_f64() * 1000.0);
    }
}

/// Writes down each slow frame of the window, from the start of its paint to its end.
pub fn watch_frames(window: &impl IsA<gtk::Widget>) {
    if !on() {
        return;
    }
    window.connect_realize(|window| {
        let Some(clock) = window.frame_clock() else { return };
        let started = Rc::new(Cell::new((Instant::now(), thread_cpu_ms())));
        let start = started.clone();
        clock.connect_before_paint(move |_| start.set((Instant::now(), thread_cpu_ms())));
        clock.connect_after_paint(move |_| {
            let (at, cpu) = started.get();
            let took = at.elapsed().as_secs_f64() * 1000.0;
            if took >= FRAME_NOTED_MS {
                eprintln!("buccanet timing: frame {took:.1} ms, cpu {:.1} ms", thread_cpu_ms() - cpu);
            }
        });
    });
}

/// The processor time the calling thread has used, in milliseconds.
fn thread_cpu_ms() -> f64 {
    let mut now = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: clock_gettime writes into the timespec it is given, which lives on this stack.
    unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut now) };
    now.tv_sec as f64 * 1000.0 + now.tv_nsec as f64 / 1_000_000.0
}
