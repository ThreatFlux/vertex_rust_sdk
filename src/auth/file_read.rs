//! Reads credential files without holding up callers or the runtime.

use std::io;
use std::path::Path;
use std::thread;

use tokio::sync::{oneshot, Mutex};

use super::in_time;

/// Reads a file outside the async runtime.
///
/// Nothing can stop a read from a volume that does not answer. Here it holds up
/// neither the callers nor the shutdown of the runtime, and there is only one.
#[derive(Default)]
pub(super) struct DetachedRead {
    /// The read that goes on after its caller gave up.
    pending: Mutex<Option<oneshot::Receiver<io::Result<String>>>>,
}

impl DetachedRead {
    pub(super) async fn run(
        &self,
        read: impl FnOnce() -> io::Result<String> + Send + 'static,
    ) -> io::Result<String> {
        let mut pending = self.pending.lock().await;
        if let Some(earlier) = pending.as_mut() {
            // What it read may be out of date by now.
            let _ = earlier.await;
            *pending = None;
        }
        let (sender, receiver) = oneshot::channel();
        thread::Builder::new().spawn(move || sender.send(read()))?;
        let result = pending.insert(receiver).await;
        *pending = None;
        drop(pending);
        result.unwrap_or_else(|_| Err(io::Error::other("the read stopped")))
    }
}

/// Read a credential file or a pipe, such as the one of a process substitution.
pub(super) async fn read_credentials(path: &Path) -> io::Result<String> {
    let path = path.to_path_buf();
    in_time(DetachedRead::default().run(move || std::fs::read_to_string(path))).await
}

/// Read a file, but no pipe or device, which can wait for ever.
pub(super) fn read_regular_file(path: &Path) -> io::Result<String> {
    if !std::fs::metadata(path)?.is_file() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "not a regular file"));
    }
    std::fs::read_to_string(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::{mpsc, Arc};
    use std::time::Duration;

    #[test]
    fn a_read_that_never_ends_holds_up_nobody() {
        const LIMIT: Duration = Duration::from_secs(10);
        let (release, released) = mpsc::channel::<()>();
        let (done, finished) = mpsc::channel();
        thread::spawn(move || {
            let runtime = tokio::runtime::Runtime::new().unwrap();
            let file = DetachedRead::default();
            let reads = Arc::new(AtomicU32::new(0));
            let count = |reads: &Arc<AtomicU32>| {
                let reads = Arc::clone(reads);
                move || Ok(format!("read {}", reads.fetch_add(1, Ordering::SeqCst) + 1))
            };
            runtime.block_on(async {
                let stalled = count(&reads);
                let stalled = move || {
                    let content = stalled();
                    let _ = released.recv();
                    content
                };
                let short = Duration::from_millis(50);
                assert!(tokio::time::timeout(short, file.run(stalled)).await.is_err());
                for _ in 0..3 {
                    let next = file.run(count(&reads));
                    assert!(tokio::time::timeout(short, next).await.is_err());
                }
                assert_eq!(reads.load(Ordering::SeqCst), 1, "more than one read waits");
                // Once the volume answers again, the file is read anew.
                release.send(()).unwrap();
                assert_eq!(file.run(count(&reads)).await.unwrap(), "read 2");

                let forever = || {
                    thread::sleep(6 * LIMIT);
                    Ok(String::new())
                };
                assert!(tokio::time::timeout(short, file.run(forever)).await.is_err());
            });
            drop(runtime);
            done.send(()).unwrap();
        });
        finished.recv_timeout(LIMIT).expect("a failed check, or a runtime that cannot stop");
    }
}
