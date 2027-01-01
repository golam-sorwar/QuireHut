use std::path::PathBuf;

/// The worker that was built together with this test. Another build, such as one for another system, has its own.
pub fn worker() -> PathBuf {
    let name = format!("quirehut-worker{}", std::env::consts::EXE_SUFFIX);
    std::env::current_exe()
        .unwrap()
        .ancestors()
        .map(|dir| dir.join(&name))
        .find(|worker| worker.is_file())
        .expect("build ff-worker first")
}
