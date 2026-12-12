//! How long the paths the person waits on take, written to standard error when the
//! `BUCCANET_TIMINGS` environment variable is set, to check the budgets: local feedback under
//! 50 ms, an optimistic message under 100 ms, a held conversation open under 250 ms.

use std::sync::OnceLock;
use std::time::Instant;

pub fn report(what: &str, started: Instant) {
    static ON: OnceLock<bool> = OnceLock::new();
    if *ON.get_or_init(|| std::env::var_os("BUCCANET_TIMINGS").is_some()) {
        eprintln!("buccanet timing: {what} {:.1} ms", started.elapsed().as_secs_f64() * 1000.0);
    }
}
