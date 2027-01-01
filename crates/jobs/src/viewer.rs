//! Client of the viewing worker. Sessions live in the broker, so a crashed or idle worker is
//! replaced and its documents reopened without the user losing an edit.
use crate::process::{start, stop, Program, Worker};
use ff_core::{
    protocol::{receive, send, Answer, Ask, Edit, Input},
    FfError, Result,
};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    io::{BufReader, BufWriter},
    path::PathBuf,
    process::{ChildStdin, ChildStdout},
    sync::{
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::SeqCst},
        Arc, Mutex, MutexGuard,
    },
    time::{Duration, Instant},
};

/// Everything needed to reopen a document as the user last saw it.
#[derive(Debug, Clone)]
pub struct Doc {
    pub id: String,
    pub input: Input,
    pub edits: Vec<Edit>,
    pub at: usize,
}

struct Live {
    _w: Worker,
    input: BufWriter<ChildStdin>,
    output: BufReader<ChildStdout>,
    open: HashSet<String>,
}
pub struct Viewer {
    exe: Program,
    scratch: PathBuf,
    live: Mutex<Option<Live>>,
    pid: AtomicU32,
    /// When the present request is overdue, in milliseconds since `begun`; 0 while idle.
    due: AtomicU64,
    /// The worker was ended because its request was overdue.
    late: AtomicBool,
    /// The worker was ended because nobody waits for the answer any more.
    unwanted: AtomicBool,
    /// Held while a request begins or ends, so that giving one up never reaches the next.
    turning: Mutex<()>,
    /// The present worker has read its whole file, so asking it for more takes little memory.
    loaded: AtomicBool,
    /// The present worker has changes that nothing else knows.
    changed: AtomicBool,
    used: Mutex<Instant>,
    begun: Instant,
}

/// Drawing or reading a page may not take longer than this.
const HANG: u64 = 120_000;
/// Requests that go through whole documents may legitimately take minutes.
const LONG: u64 = 30 * 60_000;
/// Data tools and file comparisons read whole files, so they may take as long as the other long requests.
pub fn reads_whole_files(kind: &str) -> bool {
    matches!(
        kind,
        "notes.preview"
            | "words.pages"
            | "words.read"
            | "words.list"
            | "words.preview"
            | "words.save"
            | "words.letters"
            | "sheet.summary"
            | "sheet.content"
            | "sheet.edit"
            | "sheet.check"
            | "sheet.plain"
            | "sheet.export"
            | "api.shape"
            | "api.table"
            | "api.sample"
            | "data.import"
            | "data.reconcile"
            | "data.transform"
            | "data.export"
            | "compare.files"
    )
}
fn limit(a: &Ask) -> u64 {
    match a {
        Ask::RunTool { kind, .. } if reads_whole_files(kind) || kind.starts_with("table.") => LONG,
        Ask::Open { .. }
        | Ask::Edit { .. }
        | Ask::Goto { .. }
        | Ask::Save { .. }
        | Ask::Compare { .. }
        | Ask::ComparePictures { .. }
        | Ask::Taken { .. }
        | Ask::Details { .. }
        | Ask::SplitPlan { .. }
        | Ask::Weigh { .. }
        | Ask::Check { .. }
        | Ask::Tables { .. }
        | Ask::Verify { .. }
        | Ask::AddModels { .. }
        | Ask::CheckModels
        | Ask::AddComponents { .. }
        | Ask::CheckComponents
        | Ask::Recognise { .. }
        | Ask::GuessLanguage { .. }
        | Ask::Search { .. } => LONG,
        _ => HANG,
    }
}

impl Viewer {
    pub fn new(exe: impl Into<Program>, scratch: PathBuf) -> Self {
        Self {
            exe: exe.into(),
            scratch,
            live: Mutex::new(None),
            pid: AtomicU32::new(0),
            due: AtomicU64::new(0),
            late: AtomicBool::new(false),
            unwanted: AtomicBool::new(false),
            turning: Mutex::new(()),
            loaded: AtomicBool::new(false),
            changed: AtomicBool::new(false),
            used: Mutex::new(Instant::now()),
            begun: Instant::now(),
        }
    }
    pub fn running(&self) -> bool {
        self.pid.load(SeqCst) != 0
    }
    /// Notes that the present worker has read its whole file.
    pub fn mark_loaded(&self) {
        self.loaded.store(true, SeqCst);
    }
    pub fn loaded(&self) -> bool {
        self.running() && self.loaded.load(SeqCst)
    }
    /// Notes that the present worker has changes that nothing else knows. It is not stopped for being idle, because
    /// a new one would start without them.
    fn mark_changed(&self) {
        self.changed.store(true, SeqCst);
    }
    pub fn changed(&self) -> bool {
        self.running() && self.changed.load(SeqCst)
    }

    /// Sends one request. `doc` is reopened first if the current worker does not hold it.
    pub fn ask(&self, doc: Option<&Doc>, ask: Ask) -> Result<(Answer, Vec<u8>)> {
        self.turn(doc, || true, ask, &[])
    }
    /// Send up to two Markdown documents without expanding their bytes into JSON.
    pub fn ask_markdown(&self, id: &str, request: ff_core::MdAsk, data: &[u8]) -> Result<(ff_core::MdTold, Vec<u8>)> {
        if data.len() > 64 << 20 {
            return Err(FfError::invalid("too much text to compare"));
        }
        let ask = Ask::Markdown { id: id.into(), request };
        match self.turn(None, || true, ask, data)? {
            (Answer::Markdown(t), bytes) => Ok((t, bytes)),
            _ => Err(FfError::WorkerCrashed),
        }
    }
    /// Sends one request, unless it is no longer wanted when its turn comes.
    pub fn ask_if(&self, wanted: impl FnOnce() -> bool, ask: Ask) -> Result<(Answer, Vec<u8>)> {
        self.turn(None, wanted, ask, &[])
    }
    fn turn(
        &self,
        doc: Option<&Doc>,
        wanted: impl FnOnce() -> bool,
        ask: Ask,
        data: &[u8],
    ) -> Result<(Answer, Vec<u8>)> {
        let mut live = self.live.lock().unwrap_or_else(|e| e.into_inner());
        if !wanted() {
            return Err(FfError::Cancelled);
        }
        let mut last = FfError::WorkerCrashed;
        for _ in 0..2 {
            match self.attempt(&mut live, doc, &ask, data) {
                Ok((Answer::Failed(e), _)) => return Err(e),
                Ok(a) => {
                    // Record the edit before dropping the lock used by idle cleanup.
                    if matches!(&ask, Ask::RunTool { kind, .. } if matches!(kind.as_str(), "table.change" | "table.history"))
                    {
                        self.mark_changed();
                    }
                    if let Ok(mut u) = self.used.lock() {
                        *u = Instant::now();
                    }
                    return Ok(a);
                }
                Err(Some(e)) => return Err(e),
                Err(None) => {
                    *live = None;
                    self.pid.store(0, SeqCst);
                    if self.unwanted.swap(false, SeqCst) {
                        return Err(FfError::Cancelled);
                    }
                    last = FfError::WorkerCrashed;
                    // Asking again would only take as long again.
                    if self.late.swap(false, SeqCst) {
                        last = FfError::invalid(format!(
                            "this took longer than {} minutes and was stopped",
                            limit(&ask) / 60_000
                        ));
                        break;
                    }
                }
            }
        }
        Err(last)
    }

    fn attempt(
        &self,
        live: &mut Option<Live>,
        doc: Option<&Doc>,
        ask: &Ask,
        data: &[u8],
    ) -> std::result::Result<(Answer, Vec<u8>), Option<FfError>> {
        if live.is_none() {
            let mut w = start(&self.exe, "view", &self.scratch).map_err(|_| Some(FfError::WorkerCrashed))?;
            let (Some(i), Some(o)) = (w.child.stdin.take(), w.child.stdout.take()) else {
                return Err(None);
            };
            self.loaded.store(false, SeqCst);
            self.changed.store(false, SeqCst);
            self.pid.store(w.child.id(), SeqCst);
            *live = Some(Live {
                _w: w,
                input: BufWriter::new(i),
                output: BufReader::new(o),
                open: HashSet::new(),
            });
        }
        let Some(l) = live.as_mut() else { return Err(None) };
        let mut go = |a: &Ask| -> std::result::Result<(Answer, Vec<u8>), Option<FfError>> {
            {
                let _turn = self.turn_changes();
                if self.unwanted.load(SeqCst) {
                    return Err(None);
                }
                self.due
                    .store(self.begun.elapsed().as_millis() as u64 + limit(a), SeqCst);
            }
            let r = send(&mut l.input, a, data).and_then(|_| receive::<Answer>(&mut l.output));
            let _turn = self.turn_changes();
            self.due.store(0, SeqCst);
            if self.unwanted.load(SeqCst) {
                return Err(None);
            }
            r.map_err(|_| None)
        };
        if let Some(d) = doc {
            if !l.open.contains(&d.id) {
                let r = go(&Ask::Open {
                    id: d.id.clone(),
                    input: d.input.clone(),
                    edits: d.edits.clone(),
                    at: d.at,
                })?;
                if let Answer::Failed(e) = r.0 {
                    return Err(Some(e));
                }
                l.open.insert(d.id.clone());
                if matches!(ask, Ask::Open { .. }) {
                    return Ok(r);
                }
            }
        }
        if let Ask::Close { id } = ask {
            l.open.remove(id);
        }
        go(ask)
    }
    /// Stops the worker to free its memory. Documents reopen on the next request.
    pub fn release(&self) {
        if let Ok(mut l) = self.live.try_lock() {
            *l = None;
            self.pid.store(0, SeqCst);
        }
    }
    fn turn_changes(&self) -> MutexGuard<'_, ()> {
        self.turning.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// Gives up the present request, if there is one.
    pub fn cancel(&self) {
        let _turn = self.turn_changes();
        let pid = self.pid.load(SeqCst);
        if self.due.load(SeqCst) != 0 && pid != 0 {
            self.unwanted.store(true, SeqCst);
            stop(pid);
        }
    }
    /// Gives up the present request, or the first one if it has not begun.
    fn abandon(&self) {
        let _turn = self.turn_changes();
        self.unwanted.store(true, SeqCst);
        stop(self.pid.load(SeqCst));
    }
    /// Stops the worker even while it is busy, for use when the application ends.
    pub fn end(&self) {
        let pid = self.pid.load(SeqCst);
        if self.due.load(SeqCst) != 0 && pid != 0 {
            self.late.store(true, SeqCst);
            stop(pid);
        }
        self.release();
    }
    /// Called periodically: ends a stuck request and stops a worker that had nothing to do for `idle`,
    /// unless it has changes that would be lost.
    pub fn tend(&self, idle: Duration) {
        let due = self.due.load(SeqCst);
        let pid = self.pid.load(SeqCst);
        if due != 0 && pid != 0 && self.begun.elapsed().as_millis() as u64 > due {
            self.late.store(true, SeqCst);
            stop(pid);
        }
        if self.running() && due == 0 {
            let Ok(mut live) = self.live.try_lock() else { return };
            if !self.changed() && self.used.lock().is_ok_and(|u| u.elapsed() > idle) {
                *live = None;
                self.pid.store(0, SeqCst);
            }
        }
    }
}

/// Requests that a page may give up. Each has a worker to itself, so that stopping one never stops another.
pub struct Tasks {
    exe: Program,
    scratch: PathBuf,
    all: Mutex<Running>,
}
#[derive(Default)]
struct Running {
    workers: HashMap<String, Arc<Viewer>>,
    /// Given up before they arrived here.
    early: VecDeque<String>,
    /// A worker that has finished, kept warm for the next request.
    spare: Option<Arc<Viewer>>,
}
/// Each worker is a process of its own.
const TASKS: usize = 4;

impl Tasks {
    pub fn new(exe: impl Into<Program>, scratch: PathBuf) -> Self {
        Self {
            exe: exe.into(),
            scratch,
            all: Mutex::default(),
        }
    }
    fn all(&self) -> MutexGuard<'_, Running> {
        self.all.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// Sends one request under a name that the page has made up for it.
    pub fn ask(&self, id: &str, ask: Ask) -> Result<(Answer, Vec<u8>)> {
        let worker = {
            let mut all = self.all();
            if let Some(i) = all.early.iter().position(|e| e == id) {
                all.early.remove(i);
                return Err(FfError::Cancelled);
            }
            if id.is_empty() || id.len() > 64 || all.workers.contains_key(id) {
                return Err(FfError::invalid("Start this task again."));
            }
            if all.workers.len() >= TASKS {
                return Err(FfError::invalid("Wait for another task to finish, or cancel it."));
            }
            let worker = all
                .spare
                .take()
                .unwrap_or_else(|| Arc::new(Viewer::new(self.exe.clone(), self.scratch.clone())));
            all.workers.insert(id.to_owned(), worker.clone());
            worker
        };
        let result = worker.ask(None, ask);
        let mut all = self.all();
        // An answer that came in the same moment is not wanted either.
        if all.workers.remove(id).is_none() {
            return Err(FfError::Cancelled);
        }
        all.spare = Some(worker);
        result
    }
    /// Gives a request up and ends its worker. Tells whether it was running.
    pub fn cancel(&self, id: &str) -> bool {
        let mut all = self.all();
        if let Some(worker) = all.workers.remove(id) {
            worker.abandon();
            return true;
        }
        if !id.is_empty() && id.len() <= 64 && !all.early.iter().any(|e| e == id) {
            if all.early.len() == 64 {
                all.early.pop_front();
            }
            all.early.push_back(id.to_owned());
        }
        false
    }
    /// Frees the memory of the worker that waits for more.
    pub fn release(&self) {
        self.all().spare = None;
    }
    /// Stops all of them, for use when the application ends.
    pub fn end(&self) {
        let mut all = self.all();
        all.spare = None;
        all.workers.drain().for_each(|(_, worker)| worker.abandon());
    }
    /// Called periodically, as [`Viewer::tend`].
    pub fn tend(&self, idle: Duration) {
        let all = self.all();
        for worker in all.workers.values().chain(&all.spare) {
            worker.tend(idle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_idle_viewer_releases_without_running_a_worker() {
        let dir = tempfile::tempdir().unwrap();
        let v = Viewer::new(
            Program {
                exe: dir.path().join("missing-worker"),
                languages: None,
                components: None,
            },
            dir.path().to_path_buf(),
        );
        assert!(!v.running());
        v.tend(Duration::ZERO);
        assert!(!v.running());
    }

    #[cfg(unix)]
    #[test]
    fn a_task_that_is_given_up_ends_at_once_and_leaves_the_others_alone() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        // A worker that never answers.
        let exe = dir.path().join("worker");
        std::fs::write(&exe, "#!/bin/sh\nexec /bin/sleep 60\n").unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        let tasks = Tasks::new(exe, dir.path().to_path_buf());
        // Given up before it began.
        assert!(!tasks.cancel("early"));
        assert_eq!(tasks.ask("early", Ask::Capabilities).unwrap_err(), FfError::Cancelled);
        std::thread::scope(|s| {
            let first = s.spawn(|| tasks.ask("first", Ask::Capabilities));
            let other = s.spawn(|| tasks.ask("other", Ask::Capabilities));
            let pid = |id: &str| tasks.all().workers.get(id).map_or(0, |w| w.pid.load(SeqCst));
            while pid("first") == 0 || pid("other") == 0 {
                std::thread::sleep(Duration::from_millis(5));
            }
            let began = Instant::now();
            assert!(tasks.cancel("first"));
            assert!(began.elapsed() < Duration::from_millis(150));
            assert_eq!(first.join().unwrap().unwrap_err(), FfError::Cancelled);
            assert!(began.elapsed() < Duration::from_secs(2));
            assert!(!other.is_finished());
            assert!(tasks.cancel("other"));
            assert_eq!(other.join().unwrap().unwrap_err(), FfError::Cancelled);
        });
        assert!(tasks.all().workers.is_empty());
    }
}
