//! Reads folders on several threads while one thread adds them up. Asking the drive about each
//! file takes most of the time of a map, so the answers are collected before they are needed.
use super::platform;
use crate::system_care::ordinary;
use std::{
    fs, io,
    path::PathBuf,
    sync::{mpsc, Condvar, Mutex},
    time::Duration,
};

/// Entries that travel together, so that one huge folder never sits in memory as a whole.
const BATCH: usize = 1024;

pub(super) struct Seen {
    pub entry: fs::DirEntry,
    /// Nothing when the name alone already says that this entry must not be looked at.
    pub meta: Option<io::Result<fs::Metadata>>,
    pub allocated: Option<u64>,
}

pub(super) struct Batch<T> {
    pub dir: PathBuf,
    pub tag: T,
    pub entries: io::Result<Vec<io::Result<Seen>>>,
    last: bool,
}

struct Todo<T> {
    dirs: Vec<(PathBuf, T)>,
    closed: bool,
}

struct Shared<T> {
    todo: Mutex<Todo<T>>,
    more: Condvar,
}

pub(super) struct Ahead<'a, T> {
    shared: &'a Shared<T>,
    done: mpsc::Receiver<Batch<T>>,
    /// Folders whose last batch has not arrived.
    pub open: usize,
}

impl<T> Ahead<'_, T> {
    pub fn read(&mut self, dir: PathBuf, tag: T) {
        self.open += 1;
        let mut todo = self.shared.todo.lock().unwrap_or_else(|e| e.into_inner());
        todo.dirs.push((dir, tag));
        self.shared.more.notify_one();
    }

    /// The next batch, or nothing when all folders are read or `go_on` says no.
    pub fn next(&mut self, go_on: impl Fn() -> bool) -> Option<Batch<T>> {
        while self.open > 0 && go_on() {
            match self.done.recv_timeout(Duration::from_millis(50)) {
                Ok(batch) => {
                    self.open -= usize::from(batch.last);
                    return Some(batch);
                }
                Err(mpsc::RecvTimeoutError::Timeout) => (),
                Err(mpsc::RecvTimeoutError::Disconnected) => return None,
            }
        }
        None
    }
}

impl<T> Drop for Ahead<'_, T> {
    fn drop(&mut self) {
        let mut todo = self.shared.todo.lock().unwrap_or_else(|e| e.into_inner());
        todo.closed = true;
        todo.dirs.clear();
        self.shared.more.notify_all();
    }
}

/// `skip` decides from the name and place alone. A skipped entry is reported without asking the drive.
pub(super) fn with<T: Copy + Send, R>(
    skip: &(dyn Fn(&fs::DirEntry) -> bool + Sync),
    work: impl FnOnce(&mut Ahead<'_, T>) -> R,
) -> R {
    let shared = Shared {
        todo: Mutex::new(Todo {
            dirs: vec![],
            closed: false,
        }),
        more: Condvar::new(),
    };
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get().clamp(2, 8));
    std::thread::scope(|scope| {
        let (tell, done) = mpsc::sync_channel(32);
        // Dropped before the threads are joined, which tells them to stop, also after a panic.
        let mut ahead = Ahead {
            shared: &shared,
            done,
            open: 0,
        };
        for _ in 0..threads {
            let (tell, shared) = (tell.clone(), &shared);
            scope.spawn(move || {
                while let Some((dir, tag)) = take(shared) {
                    if list(&dir, tag, skip, &tell).is_err() {
                        return;
                    }
                }
            });
        }
        drop(tell);
        work(&mut ahead)
    })
}

fn take<T>(shared: &Shared<T>) -> Option<(PathBuf, T)> {
    let mut todo = shared.todo.lock().unwrap_or_else(|e| e.into_inner());
    loop {
        if todo.closed {
            return None;
        }
        if let Some(next) = todo.dirs.pop() {
            return Some(next);
        }
        todo = shared.more.wait(todo).unwrap_or_else(|e| e.into_inner());
    }
}

fn list<T: Copy>(
    dir: &std::path::Path,
    tag: T,
    skip: &(dyn Fn(&fs::DirEntry) -> bool + Sync),
    tell: &mpsc::SyncSender<Batch<T>>,
) -> Result<(), mpsc::SendError<Batch<T>>> {
    let send = |entries, last| {
        tell.send(Batch {
            dir: dir.to_owned(),
            tag,
            entries,
            last,
        })
    };
    let reader = match fs::read_dir(dir) {
        Ok(reader) => reader,
        Err(e) => return send(Err(e), true),
    };
    let mut found = Vec::new();
    for entry in reader {
        found.push(entry.map(|entry| {
            let meta = (!skip(&entry)).then(|| entry.metadata());
            let allocated = match &meta {
                Some(Ok(m)) if ordinary(m) && m.is_file() => platform::allocated(&entry, m),
                _ => None,
            };
            Seen { entry, meta, allocated }
        }));
        if found.len() == BATCH {
            send(Ok(std::mem::take(&mut found)), false)?;
        }
    }
    send(Ok(found), true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_entry_arrives_once_and_a_skipped_name_is_never_looked_at() {
        let home = tempfile::tempdir().unwrap();
        for dir in ["a", "a/b", "wide"] {
            fs::create_dir(home.path().join(dir)).unwrap();
        }
        for n in 0..BATCH * 2 + 5 {
            fs::write(home.path().join("wide").join(n.to_string()), b"x").unwrap();
        }
        fs::write(home.path().join("a/b/private"), b"secret").unwrap();
        let (mut files, mut skipped) = (0, 0);
        with(&|entry| entry.file_name() == "private", |ahead| {
            ahead.read(home.path().to_owned(), ());
            while let Some(batch) = ahead.next(|| true) {
                for seen in batch.entries.unwrap() {
                    let seen = seen.unwrap();
                    match seen.meta {
                        None => skipped += 1,
                        Some(meta) if meta.as_ref().unwrap().is_dir() => ahead.read(seen.entry.path(), ()),
                        Some(_) => files += 1,
                    }
                }
            }
            assert_eq!(ahead.open, 0);
        });
        assert_eq!((files, skipped), (BATCH * 2 + 5, 1));
    }

    #[test]
    fn stopping_early_or_a_missing_folder_ends_all_threads() {
        let home = tempfile::tempdir().unwrap();
        for n in 0..200 {
            fs::create_dir(home.path().join(n.to_string())).unwrap();
        }
        with(&|_| false, |ahead| {
            for n in 0..200 {
                ahead.read(home.path().join(n.to_string()), ());
            }
            assert!(ahead.next(|| false).is_none());
            assert_eq!(ahead.open, 200);
        });
        with(&|_| false, |ahead| {
            ahead.read(home.path().join("missing"), ());
            assert!(ahead.next(|| true).unwrap().entries.is_err());
            assert!(ahead.next(|| true).is_none());
        });
    }
}
