//! Throwaway (#727): a per-process ring of still-image events, dumped when a
//! render test times out.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::Instant;

static RING: Mutex<Option<(Instant, VecDeque<String>)>> = Mutex::new(None);

/// Records `line`, with the time since the ring was cleared.
pub fn note(line: impl FnOnce() -> String) {
    let mut ring = RING.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let (start, lines) = ring.get_or_insert_with(|| (Instant::now(), VecDeque::new()));
    let at = start.elapsed().as_secs_f64();
    let thread = std::thread::current().name().unwrap_or("?").to_owned();
    lines.push_back(format!("{at:9.4}s [{thread}] {}", line()));
    if lines.len() > 400 {
        lines.pop_front();
    }
}

/// Empties the ring, at a new map.
pub fn clear() {
    *RING.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
}

/// Logs the ring at WARN.
pub fn dump() {
    let ring = RING.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((_, lines)) = ring.as_ref() {
        for line in lines {
            tracing::warn!("diag727 {line}");
        }
    }
}
