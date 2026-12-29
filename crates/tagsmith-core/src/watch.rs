//! Tells when something under the open folder changed on disk.

use std::path::Path;
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::time::Duration;

use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};

/// How long the folder must be quiet before a change is reported, so copying
/// an album in is one change.
const QUIET: Duration = Duration::from_millis(800);

/// Watching stops when this is dropped.
pub struct Watch {
    _watcher: RecommendedWatcher,
}

/// Call `changed` (from another thread) after files under `root` change; it
/// returns false to stop. Tagsmith's own saves are reported too: `folder::scan`
/// sees that nothing is new.
pub fn start(root: &Path, mut changed: impl FnMut() -> bool + Send + 'static) -> Result<Watch, String> {
    let (tx, rx) = channel::<()>();
    let mut watcher = notify::recommended_watcher(move |e: notify::Result<notify::Event>| {
        // Reading a file is an event as well (Access): not a change. An error
        // can mean missed events, so look again then too.
        let relevant = e.map_or(true, |e| {
            matches!(e.kind, EventKind::Any | EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_))
        });
        if relevant {
            let _ = tx.send(());
        }
    })
    .map_err(|e| e.to_string())?;
    watcher.watch(root, RecursiveMode::Recursive).map_err(|e| e.to_string())?;
    std::thread::spawn(move || {
        while rx.recv().is_ok() {
            loop {
                match rx.recv_timeout(QUIET) {
                    Ok(()) => continue,
                    Err(RecvTimeoutError::Timeout) => break,
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
            if !changed() {
                return;
            }
        }
    });
    Ok(Watch { _watcher: watcher })
}
