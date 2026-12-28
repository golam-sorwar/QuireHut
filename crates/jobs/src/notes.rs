//! Private notes about work in progress, so an unexpected end doesn't lose the rest of it.
//!
//! Each run of the application writes into a folder of its own. A note is one JSON file, and a list beside it
//! that only grows: one short line for each file that is over.
use ff_core::{FfError, Result};
use serde::{de::DeserializeOwned, Serialize};
use std::{
    fs::{self, OpenOptions},
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
};

const LIMIT: u64 = 512 << 20;

/// Whether the run that a working folder belongs to still goes on: then it holds the lock in there, and the
/// process that took the lock is still the one that goes on.
///
/// The folder alone says nothing. One of a killed run stays when it can't be removed, as on Windows for as long
/// as a process that run had started keeps a file open.
///
/// A lock belongs to the open file, not to the process. A program that this run starts holds a copy of every
/// open file from the moment it is forked until it has started, and keeps that copy for good when the start
/// fails before then. When the run is killed in between, the copy keeps the lock held although the run is over,
/// so the process that took the lock is written down beside it and asked for as well.
pub fn goes_on(work: &Path) -> bool {
    let Ok(file) = fs::File::open(work.join("lock")) else {
        return false;
    };
    if file.try_lock().is_ok() {
        return false;
    }
    match owner(work) {
        Ok(Some(owner)) => owner.still_runs(),
        // Only a lock from an older version, which names no owner, is decided by the lock alone.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => true,
        // An owner that is there but can't be read or understood never makes an ended run look alive.
        Ok(None) | Err(_) => false,
    }
}

/// The process that took the lock of a working folder.
#[derive(Debug, PartialEq)]
struct Owner {
    pid: u32,
    /// Tells this process from a later one that was given the same number.
    started: u64,
}

/// Opens the owner file of a working folder. A link in its place is refused rather than followed.
fn open_owner(work: &Path) -> std::io::Result<fs::File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW);
    }
    options.open(work.join("owner"))
}

/// Writes down the current process as the owner of a working folder it has just locked. The owner is kept in a
/// file of its own, so that the lock itself stays empty.
///
/// The owner is written whole under another name and then renamed, so it is never read half written. Nothing is
/// left under that other name when writing or renaming fails.
pub fn keep_owner(work: &Path) -> std::io::Result<()> {
    let started = started(std::process::id())
        .ok_or_else(|| std::io::Error::other("the start of this process could not be read"))?;
    let part = work.join("owner.part");
    let written = (|| {
        let mut options = OpenOptions::new();
        options.create(true).write(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600).custom_flags(libc::O_NOFOLLOW);
        }
        let mut file = options.open(&part)?;
        file.write_all(format!("{} {started}\n", std::process::id()).as_bytes())?;
        file.sync_all()?;
        drop(file);
        let owner = work.join("owner");
        // Windows doesn't rename over a file that is there.
        if cfg!(windows) && owner.symlink_metadata().is_ok() {
            fs::remove_file(&owner)?;
        }
        fs::rename(&part, &owner)
    })();
    if written.is_err() {
        let _ = fs::remove_file(&part);
    }
    written
}

/// The owner of a working folder: nothing when the file is there but isn't a whole owner, and the error of
/// opening it, such as `NotFound`, otherwise.
fn owner(work: &Path) -> std::io::Result<Option<Owner>> {
    let mut text = String::new();
    open_owner(work)?.take(128).read_to_string(&mut text)?;
    let Some((pid, started)) = text.trim_end().split_once(' ') else {
        return Ok(None);
    };
    Ok(pid
        .parse()
        .ok()
        .zip(started.parse().ok())
        .map(|(pid, started)| Owner { pid, started }))
}

impl Owner {
    fn still_runs(&self) -> bool {
        started(self.pid) == Some(self.started)
    }
}

/// When the process with this number started, which differs between two processes with the same number.
/// Nothing when there is no such process, or when it has ended and only waits to be collected.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn started(pid: u32) -> Option<u64> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // The name of the program may hold spaces; the fields after it start behind the last closing bracket.
    let fields: Vec<&str> = stat.get(stat.rfind(')')? + 1..)?.split_whitespace().collect();
    if matches!(fields.first(), Some(&"Z" | &"X")) {
        return None;
    }
    fields.get(19)?.parse().ok()
}

#[cfg(target_os = "macos")]
fn started(pid: u32) -> Option<u64> {
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of_val(&info) as i32;
    // SAFETY: the structure is writable for `size` bytes, and the call writes nothing beyond it.
    let n = unsafe { libc::proc_pidinfo(pid as i32, libc::PROC_PIDTBSDINFO, 0, (&raw mut info).cast(), size) };
    // 5 is SZOMB: the process has ended and only waits to be collected.
    (n == size && info.pbi_pid == pid && info.pbi_status != 5)
        .then_some((info.pbi_start_tvsec << 20) | info.pbi_start_tvusec)
}

#[cfg(windows)]
fn started(pid: u32) -> Option<u64> {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, FILETIME, STILL_ACTIVE},
        System::Threading::{GetExitCodeProcess, GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
    };
    // SAFETY: the process is only asked about, and the handle is closed once.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return None;
        }
        let [mut start, mut end, mut kernel, mut user] = [FILETIME::default(); 4];
        let timed = GetProcessTimes(handle, &mut start, &mut end, &mut kernel, &mut user) != 0;
        let mut code = 0u32;
        let known = GetExitCodeProcess(handle, &mut code) != 0;
        CloseHandle(handle);
        (timed && known && code == STILL_ACTIVE as u32)
            .then_some(u64::from(start.dwHighDateTime) << 32 | u64::from(start.dwLowDateTime))
    }
}

#[cfg(not(any(target_os = "linux", target_os = "android", target_os = "macos", windows)))]
fn started(pid: u32) -> Option<u64> {
    // Elsewhere only the existence of the process can be asked for.
    #[cfg(unix)]
    {
        let exists = pid.try_into().is_ok_and(|pid: libc::pid_t| {
            // SAFETY: signal 0 only checks whether the process exists.
            unsafe { libc::kill(pid, 0) == 0 }
        });
        exists.then_some(0)
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
        None
    }
}

#[derive(Debug, Clone)]
pub struct Notes {
    root: PathBuf,
    /// Working folders of runs.
    work: PathBuf,
    run: String,
}
fn plain(n: &str) -> bool {
    !n.is_empty() && n.len() <= 64 && n.bytes().all(|c| c.is_ascii_alphanumeric())
}
fn private(p: &Path, append: bool) -> std::io::Result<fs::File> {
    let mut o = OpenOptions::new();
    o.create(true).append(append).write(true).truncate(!append);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    o.open(p)
}
impl Notes {
    pub fn new(root: PathBuf, work: PathBuf, run: &str) -> Self {
        Self {
            root,
            work,
            run: run.into(),
        }
    }
    fn own(&self, id: &str, ending: &str) -> PathBuf {
        self.root.join(&self.run).join(format!("{id}.{ending}"))
    }
    pub fn begin(&self, id: &str, what: &impl Serialize) -> Result<()> {
        let dir = self.root.join(&self.run);
        fs::create_dir_all(&dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for d in [&self.root, &dir] {
                fs::set_permissions(d, fs::Permissions::from_mode(0o700))?;
            }
        }
        let b = serde_json::to_vec(what).map_err(|_| FfError::invalid("note"))?;
        // Under another name until it is whole, so half a note is never read.
        let part = self.own(id, "part");
        let mut f = private(&part, false)?;
        f.write_all(&b)?;
        f.sync_all()?;
        fs::rename(part, self.own(id, "json"))?;
        Ok(())
    }
    /// Save all completed rows before replacing another run's recovery note.
    pub(crate) fn checkpoint(&self, id: &str, rows: impl Iterator<Item = impl Serialize>) -> Result<()> {
        let mut file = private(&self.own(id, "log"), false)?;
        for row in rows {
            serde_json::to_writer(&mut file, &row).map_err(|_| FfError::invalid("could not save transfer progress"))?;
            file.write_all(b"\n")?;
        }
        file.sync_all()?;
        Ok(())
    }

    /// Adds a line. Without a note there is nothing to add to.
    pub fn add(&self, id: &str, line: &impl Serialize) {
        if !self.own(id, "json").exists() {
            return;
        }
        // Work goes on when a line can't be written; that file is then only looked at again.
        let _ = serde_json::to_vec(line).map(|mut b| {
            b.push(b'\n');
            private(&self.own(id, "log"), true).and_then(|mut f| f.write_all(&b))
        });
    }
    pub fn end(&self, id: &str) {
        self.remove(&self.root.join(&self.run), id);
    }
    /// Everything this run has noted, when it ends in the usual way.
    pub fn end_all(&self) {
        let _ = fs::remove_dir_all(self.root.join(&self.run));
        let _ = fs::remove_dir(&self.root);
    }
    fn remove(&self, dir: &Path, id: &str) {
        for e in ["json", "log", "part"] {
            let _ = fs::remove_file(dir.join(format!("{id}.{e}")));
        }
        // These only succeed once the folders are empty.
        let _ = fs::remove_dir(dir);
        let _ = fs::remove_dir(&self.root);
    }

    /// Notes that runs which are over have left behind, as `run/id`.
    pub fn left(&self) -> Vec<String> {
        let mut out = vec![];
        for run in fs::read_dir(&self.root).into_iter().flatten().flatten() {
            let name = run.file_name().to_string_lossy().into_owned();
            if !plain(&name) || name == self.run || goes_on(&self.work.join(&name)) {
                continue;
            }
            for f in fs::read_dir(run.path()).into_iter().flatten().flatten() {
                let file = f.file_name().to_string_lossy().into_owned();
                if let Some(id) = file.strip_suffix(".json").filter(|i| plain(i)) {
                    out.push(format!("{name}/{id}"));
                }
            }
        }
        out.sort();
        out
    }
    fn place<'a>(&self, id: &'a str) -> Result<(PathBuf, &'a str)> {
        id.split_once('/')
            .filter(|(r, i)| plain(r) && plain(i) && *r != self.run)
            .map(|(r, i)| (self.root.join(r), i))
            .ok_or_else(|| FfError::invalid("interrupted work"))
    }
    /// A note and its lines. A line that was cut off by the end is left out.
    pub fn read<T: DeserializeOwned, L: DeserializeOwned>(&self, id: &str) -> Result<(T, Vec<L>)> {
        let gone = || FfError::invalid("this work is no longer known");
        let (dir, i) = self.place(id)?;
        let p = dir.join(format!("{i}.json"));
        if fs::metadata(&p).map_err(|_| gone())?.len() > LIMIT {
            return Err(gone());
        }
        let note = serde_json::from_slice(&fs::read(p)?).map_err(|_| gone())?;
        let lines = fs::File::open(dir.join(format!("{i}.log"))).map_or(vec![], |f| {
            BufReader::new(f.take(LIMIT))
                .split(b'\n')
                .map_while(std::result::Result::ok)
                .filter_map(|l| serde_json::from_slice(&l).ok())
                .collect()
        });
        Ok((note, lines))
    }
    pub fn forget(&self, id: &str) -> Result<()> {
        let (dir, i) = self.place(id)?;
        self.remove(&dir, i);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command as Process;
    #[test]
    fn notes_outlive_a_crash_and_stay_inside_their_folder() {
        let t = tempfile::tempdir().unwrap();
        let notes = |run: &str| Notes::new(t.path().join("n"), t.path().join("work"), run);
        let (a, b) = (notes("run1"), notes("run2"));
        a.add("x", &1);
        a.begin("x", &["one", "two"]).unwrap();
        a.add("x", &1);
        a.add("x", &2);
        // The end came in the middle of a line.
        private(&a.own("x", "log"), true).unwrap().write_all(b"{\"cu").unwrap();
        fs::create_dir_all(t.path().join("work/run1")).unwrap();
        let lock = fs::File::create(t.path().join("work/run1/lock")).unwrap();
        lock.try_lock().unwrap();
        assert!(b.left().is_empty(), "that run still works");
        // The folder of a killed run can't always be removed, and it must not hide what is left.
        lock.unlock().unwrap();
        assert_eq!(b.left(), ["run1/x"]);
        fs::remove_dir_all(t.path().join("work/run1")).unwrap();
        assert_eq!(b.left(), ["run1/x"]);
        let (n, l): (Vec<String>, Vec<u32>) = b.read("run1/x").unwrap();
        assert_eq!((n.len(), l), (2, vec![1, 2]));
        assert!(b.forget("../run1/x").is_err() && b.read::<u8, u8>("run1/../x").is_err());
        b.forget("run1/x").unwrap();
        assert!(!t.path().join("n").exists());
    }

    /// Holds the lock of `work/run1` the way a program that was being started keeps its copy.
    fn held_copy(t: &Path) -> fs::File {
        fs::create_dir_all(t.join("work/run1")).unwrap();
        let lock = fs::File::create(t.join("work/run1/lock")).unwrap();
        lock.try_lock().unwrap();
        lock
    }

    #[test]
    fn a_lock_kept_by_a_started_program_does_not_hide_the_notes_of_a_killed_run() {
        let t = tempfile::tempdir().unwrap();
        let notes = |run: &str| Notes::new(t.path().join("n"), t.path().join("work"), run);
        let killed = notes("run1");
        killed.begin("x", &["one", "two"]).unwrap();
        killed.add("x", &1);
        let copy = held_copy(t.path());
        // The run that took the lock has ended, but the copy still holds the lock.
        let mut ended = Process::new(std::env::current_exe().unwrap())
            .args(["--exact", "tests::a_process_that_ends"])
            .spawn()
            .unwrap();
        let gone = ended.id();
        assert!(ended.wait().unwrap().success());
        writeln!(fs::File::create(t.path().join("work/run1/owner")).unwrap(), "{gone} 0").unwrap();
        let next = notes("run2");
        assert_eq!(next.left(), ["run1/x"], "the run that took the lock is over");
        let (all, over): (Vec<String>, Vec<u32>) = next.read("run1/x").unwrap();
        assert_eq!((all.len(), over), (2, vec![1]));
        drop(copy);
    }

    #[test]
    fn a_process_that_ends() {}

    #[test]
    fn the_notes_of_a_run_that_still_works_stay_hidden_while_its_lock_is_held() {
        let t = tempfile::tempdir().unwrap();
        let notes = |run: &str| Notes::new(t.path().join("n"), t.path().join("work"), run);
        notes("run1").begin("x", &["one"]).unwrap();
        let lock = held_copy(t.path());
        keep_owner(&t.path().join("work/run1")).unwrap();
        let next = notes("run2");
        assert!(next.left().is_empty(), "that run still works");
        // A lock from an older version names no owner, and is held only by a run that still works.
        fs::remove_file(t.path().join("work/run1/owner")).unwrap();
        assert_eq!(fs::metadata(t.path().join("work/run1/lock")).unwrap().len(), 0);
        assert!(next.left().is_empty(), "that run still works");
        lock.unlock().unwrap();
        assert_eq!(next.left(), ["run1/x"]);
    }

    #[test]
    fn a_reused_process_number_does_not_hide_the_notes_of_a_killed_run() {
        let t = tempfile::tempdir().unwrap();
        let notes = |run: &str| Notes::new(t.path().join("n"), t.path().join("work"), run);
        notes("run1").begin("x", &["one", "two"]).unwrap();
        let copy = held_copy(t.path());
        // The number belongs to this process now, but the run that took the lock started at another time.
        let started = started(std::process::id()).unwrap();
        let owner = t.path().join("work/run1/owner");
        writeln!(
            fs::File::create(&owner).unwrap(),
            "{} {}",
            std::process::id(),
            started.wrapping_add(1)
        )
        .unwrap();
        let work = t.path().join("work/run1");
        assert!(!goes_on(&work), "the run that took the lock is over");
        assert_eq!(notes("run2").left(), ["run1/x"]);
        // The same number with the same start is the run itself, which still works.
        writeln!(fs::File::create(&owner).unwrap(), "{} {started}", std::process::id()).unwrap();
        assert!(goes_on(&work));
        assert!(notes("run2").left().is_empty());
        drop(copy);
    }

    #[test]
    fn an_owner_that_is_not_whole_does_not_hide_the_notes_of_a_killed_run() {
        let t = tempfile::tempdir().unwrap();
        let notes = |run: &str| Notes::new(t.path().join("n"), t.path().join("work"), run);
        notes("run1").begin("x", &["one", "two"]).unwrap();
        let copy = held_copy(t.path());
        let work = t.path().join("work/run1");
        for text in ["", "12345", "corrupt", "1 2 3", "x y\n"] {
            fs::write(work.join("owner"), text).unwrap();
            assert!(!goes_on(&work), "{text:?}");
            assert_eq!(notes("run2").left(), ["run1/x"], "{text:?}");
        }
        // An owner that can't be read as text is no different.
        fs::write(work.join("owner"), [0xff, 0xfe]).unwrap();
        assert!(!goes_on(&work));
        assert_eq!(notes("run2").left(), ["run1/x"]);
        drop(copy);
    }

    #[cfg(unix)]
    #[test]
    fn an_owner_that_is_a_link_is_not_followed() {
        let t = tempfile::tempdir().unwrap();
        let notes = |run: &str| Notes::new(t.path().join("n"), t.path().join("work"), run);
        notes("run1").begin("x", &["one"]).unwrap();
        let copy = held_copy(t.path());
        let work = t.path().join("work/run1");
        keep_owner(&work).unwrap();
        fs::rename(work.join("owner"), t.path().join("elsewhere")).unwrap();
        std::os::unix::fs::symlink(t.path().join("elsewhere"), work.join("owner")).unwrap();
        assert!(!goes_on(&work));
        assert_eq!(notes("run2").left(), ["run1/x"]);
        drop(copy);
    }

    #[test]
    fn the_owner_is_written_whole_and_nothing_else_is_left() {
        let t = tempfile::tempdir().unwrap();
        let work = t.path().join("work/run1");
        fs::create_dir_all(&work).unwrap();
        keep_owner(&work).unwrap();
        // Written again over the owner that is there.
        keep_owner(&work).unwrap();
        assert_eq!(
            owner(&work).unwrap(),
            Some(Owner {
                pid: std::process::id(),
                started: started(std::process::id()).unwrap(),
            })
        );
        let names: Vec<_> = fs::read_dir(&work)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["owner"]);
        // When the owner can't be put in place, the part written before is removed again.
        fs::remove_file(work.join("owner")).unwrap();
        fs::create_dir(work.join("owner")).unwrap();
        assert!(keep_owner(&work).is_err());
        assert!(!work.join("owner.part").exists());
    }
}
