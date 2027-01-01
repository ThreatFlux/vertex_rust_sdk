//! File access that holds up neither callers nor the runtime.

use std::io::{Error, ErrorKind, Result};
use std::path::Path;
use std::{env, fs, thread};

use tokio::sync::{oneshot, Mutex};

use super::in_time;

/// Does file work outside the async runtime, with a deadline.
///
/// Nothing can stop a call to a volume that does not answer. Here it holds up
/// neither the callers nor the shutdown of the runtime, and there is only one.
pub(super) struct Detached<T> {
    /// The work that goes on after its caller gave up.
    pending: Mutex<Option<oneshot::Receiver<Result<T>>>>,
}

impl<T> Default for Detached<T> {
    fn default() -> Self {
        Self { pending: Mutex::new(None) }
    }
}

impl<T: Send + 'static> Detached<T> {
    pub(super) async fn run(&self, work: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
        in_time(async {
            let mut pending = self.pending.lock().await;
            if let Some(earlier) = pending.as_mut() {
                // What it found may be out of date by now.
                let _ = earlier.await;
                *pending = None;
            }
            let (sender, receiver) = oneshot::channel();
            thread::Builder::new().spawn(move || sender.send(work()))?;
            let result = pending.insert(receiver).await;
            *pending = None;
            drop(pending);
            result.unwrap_or_else(|_| Err(Error::other("the read stopped")))
        })
        .await
    }
}

/// Read a file that has to be there.
pub(super) async fn read(path: &Path) -> Result<String> {
    let path = path.to_path_buf();
    Detached::default().run(move || read_regular_file(&path)).await
}

/// Read a file, but no pipe or device. Those can wait for ever, and a read that
/// nobody waits for any more would take what the next one needs.
pub(super) fn read_regular_file(path: &Path) -> Result<String> {
    if !fs::metadata(path)?.is_file() {
        return Err(Error::new(ErrorKind::InvalidInput, "not a regular file"));
    }
    fs::read_to_string(path)
}

/// Read a file, or find that nothing has its path.
pub(super) fn read_if_present(path: &Path) -> Result<Option<String>> {
    match read_regular_file(path) {
        Err(error) if error.kind() == ErrorKind::NotFound && is_absent(path) => Ok(None),
        content => content.map(Some),
    }
}

/// Whether nothing has this path.
///
/// Reading through a link whose target is gone, such as an unmounted volume, also
/// says "not found". That counts as a file, for a link anywhere in the path.
fn is_absent(path: &Path) -> bool {
    for entry in path.ancestors() {
        match fs::symlink_metadata(entry) {
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(_) => return false,
            // The path ends in this directory, unless it is a broken link.
            Ok(_) => return entry != path && fs::metadata(entry).is_ok(),
        }
    }
    true
}

/// Whether a program in `PATH` has this name, even one that does not start, such
/// as a broken link or a script without its interpreter.
pub(super) async fn is_in_path(program: &'static str) -> Result<bool> {
    // Windows looks for other file names than this one.
    if !cfg!(unix) {
        return Ok(false);
    }
    let path = env::var_os("PATH").unwrap_or_default();
    let search = move || {
        let mut directories = env::split_paths(&path);
        Ok(directories.any(|directory| fs::symlink_metadata(directory.join(program)).is_ok()))
    };
    Detached::default().run(search).await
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
            let file = Detached::default();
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
