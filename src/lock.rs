//! Makes sure that only one program at a time changes the entries.
//!
//! The lock is a file that only one program can create. The file locks of the operating system
//! don't work here: Windows programs can't lock files inside WSL, and the other way around.

use std::{fs::{self, OpenOptions}, io::{Error, ErrorKind, Result, Write}, path::{Path, PathBuf}, thread::sleep, time::{Duration, Instant, SystemTime}};

const LOCK_FILE: &str = "entries.lock";
/// If the same lock stays for this long, the program that created it is gone.
const TIMEOUT: Duration = Duration::from_secs(5);
const INTERVAL: Duration = Duration::from_millis(5);
/// How long to wait after taking over a lock, in case another program does so at the same time.
const SETTLING_TIME: Duration = Duration::from_millis(100);
/// How long to repeat something that Windows denies.
const RETRY_TIME: Duration = Duration::from_secs(1);

/// The right to change the entries in a folder. Ends when it is dropped.
pub struct Lock {
    path: PathBuf,
    /// The content of the file, which is different for each lock.
    content: String
}

impl Lock {
    /// Waits until no other program changes the entries in the folder.
    pub fn acquire(folder: &Path) -> Result<Self> {
        Self::acquire_with_timeout(folder, TIMEOUT)
    }

    fn acquire_with_timeout(folder: &Path, timeout: Duration) -> Result<Self> {
        let time = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_nanos();
        let lock = Self {
            path: folder.join(LOCK_FILE),
            content: format!("{} {:?} {}", std::process::id(), std::thread::current().id(), time)
        };
        let mut seen = None;
        let mut seen_since = Instant::now();

        loop {
            match retry(|| OpenOptions::new().write(true).create_new(true).open(&lock.path)) {
                Ok(mut file) => {
                    file.write_all(lock.content.as_bytes())?;
                    return Ok(lock);
                },
                // In a Windows folder, Linux programs can't find the file while it is being deleted.
                Err(error) if error.kind() == ErrorKind::AlreadyExists || (error.kind() == ErrorKind::NotFound && folder.is_dir()) => {
                    let current = fs::read_to_string(&lock.path).ok();

                    if current != seen {
                        seen = current;
                        seen_since = Instant::now();
                    } else if seen_since.elapsed() >= timeout {
                        // Something that can't be read isn't one of our locks.
                        if seen.is_none() {
                            return Err(error);
                        }
                        if lock.take_over()? {
                            return Ok(lock);
                        }
                        seen_since = Instant::now();
                    }
                },
                Err(error) => return Err(error)
            }

            sleep(INTERVAL);
        }
    }

    /// Replaces the lock of a program that is gone. If several programs do so at the same time,
    /// the last one gets the lock. Returns whether it was this one.
    fn take_over(&self) -> Result<bool> {
        let time = self.content.rsplit(' ').next().unwrap_or_default();
        let temporary_path = self.path.with_extension(format!("lock.{}", time));

        fs::write(&temporary_path, &self.content)?;

        if let Err(error) = retry(|| fs::rename(&temporary_path, &self.path)) {
            let _ = fs::remove_file(&temporary_path);
            return Err(error);
        }

        sleep(SETTLING_TIME);

        Ok(self.is_held())
    }

    fn is_held(&self) -> bool {
        retry(|| fs::read_to_string(&self.path)).map_or(false, |content| content == self.content)
    }

    /// Fails if another program took over the lock, because this one was stopped for too long.
    pub fn check(&self) -> Result<()> {
        if self.is_held() { Ok(()) } else {
            Err(Error::new(ErrorKind::Other, "Another program took over the change, because this one took too long."))
        }
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        if self.is_held() {
            // If this fails, the next program waits until it can take over the lock.
            let _ = retry(|| fs::remove_file(&self.path));
        }
    }
}

/// Repeats an action for a moment if Windows denies it, which it does while
/// another program has the file open. On other systems, waiting wouldn't help.
pub fn retry<T>(mut action: impl FnMut() -> Result<T>) -> Result<T> {
    let start = Instant::now();

    loop {
        match action() {
            Err(error) if cfg!(windows) && error.kind() == ErrorKind::PermissionDenied && start.elapsed() < RETRY_TIME => sleep(INTERVAL),
            result => return result
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;

    const SHORT: Duration = Duration::from_millis(50);

    fn files(folder: &Path) -> usize {
        fs::read_dir(folder).unwrap().count()
    }

    #[test]
    fn test_only_one_at_a_time() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("count");
        fs::write(&path, "0").unwrap();

        let threads: Vec<_> = (0..8).map(|_| {
            let (folder, path) = (folder.path().to_owned(), path.clone());

            std::thread::spawn(move || for _ in 0..25 {
                let _lock = Lock::acquire(&folder).unwrap();
                let count: u32 = fs::read_to_string(&path).unwrap().parse().unwrap();
                fs::write(&path, (count + 1).to_string()).unwrap();
            })
        }).collect();

        for thread in threads {
            thread.join().unwrap();
        }

        assert_eq!(fs::read_to_string(path).unwrap(), "200");
        assert_eq!(files(folder.path()), 1);
    }

    #[test]
    fn test_takes_over_a_leftover_lock_only_once() {
        let folder = tempfile::tempdir().unwrap();
        // An empty file is left over if the program ended before it wrote the content.
        for content in &["", "leftover"] {
            fs::write(folder.path().join(LOCK_FILE), content).unwrap();
            let holders = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));

            let threads: Vec<_> = (0..8).map(|_| {
                let (folder, holders) = (folder.path().to_owned(), holders.clone());

                std::thread::spawn(move || {
                    // Longer than any of the others holds the lock
                    let lock = Lock::acquire_with_timeout(&folder, Duration::from_millis(500)).unwrap();
                    assert_eq!(holders.fetch_add(1, std::sync::atomic::Ordering::SeqCst), 0);
                    sleep(Duration::from_millis(10));
                    lock.check().unwrap();
                    holders.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
                })
            }).collect();

            for thread in threads {
                thread.join().unwrap();
            }
            assert_eq!(files(folder.path()), 0);
        }
    }

    #[test]
    fn test_lost_lock() {
        let folder = tempfile::tempdir().unwrap();
        let lost = Lock::acquire(folder.path()).unwrap();
        let new = Lock::acquire_with_timeout(folder.path(), SHORT).unwrap();

        assert!(lost.check().unwrap_err().to_string().contains("took over"));
        // Must not remove the lock of the other one.
        drop(lost);
        new.check().unwrap();
        drop(new);
        assert_eq!(files(folder.path()), 0);
    }

    #[test]
    fn test_errors() {
        let folder = tempfile::tempdir().unwrap();
        assert!(Lock::acquire(&folder.path().join("missing")).is_err());

        fs::create_dir(folder.path().join(LOCK_FILE)).unwrap();
        assert!(Lock::acquire_with_timeout(folder.path(), SHORT).is_err());
    }
}
