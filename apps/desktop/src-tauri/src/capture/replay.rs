//! Rolling replay buffer and sound-only take helpers for screen capture.
use ff_core::capture::{TakePart, TakePartKind};
use ff_core::FfError;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// Name of the private directory that holds staged replay segments.
pub const REPLAY_DIR_NAME: &str = "replay-buffer";
/// Allowed rolling window lengths, in minutes.
pub const ALLOWED_MINUTES: [u32; 3] = [1, 2, 5];
/// Default rolling window length when the buffer is turned on.
pub const DEFAULT_MINUTES: u32 = 2;
/// Nominal length of one replay segment, in milliseconds.
pub const SEGMENT_DURATION_MS: u64 = 60_000;
/// Hard disk budget for all staged replay segments combined (512 MiB).
pub const MAX_BUFFER_BYTES: u64 = 512 << 20;
/// Upper bound on bars produced for a sound-wave preview.
pub const MAX_WAVEFORM_BARS: usize = 4_096;
/// Upper bound on audio samples inspected during one waveform pass.
pub const MAX_WAVEFORM_SAMPLES: usize = 16_000_000;

const MAX_SEGMENT_NAME_LEN: usize = 128;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Metadata for one staged replay segment. `file_name` is a plain name, never a path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SegmentMeta {
    pub id: u64,
    pub file_name: String,
    pub start_ms: u64,
    pub duration_ms: u64,
    pub bytes: u64,
    pub created_at_ms: u64,
}

impl SegmentMeta {
    fn end_ms(&self) -> u64 {
        self.start_ms.saturating_add(self.duration_ms)
    }
}

/// Ordered segments and timing summary used to promote the replay buffer into a take.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplaySnapshot {
    pub segments: Vec<SegmentMeta>,
    pub start_ms: u64,
    pub duration_ms: u64,
    pub total_bytes: u64,
}

impl ReplaySnapshot {
    /// Builds take part descriptors using opaque segment handles, never filesystem paths.
    pub fn take_parts(&self, kind: TakePartKind, handle_prefix: &str) -> Vec<TakePart> {
        self.segments
            .iter()
            .map(|seg| TakePart {
                kind,
                file: format!("{handle_prefix}-{}", seg.id),
                start_ms: seg.start_ms.saturating_sub(self.start_ms),
                duration_ms: seg.duration_ms,
            })
            .collect()
    }
}

/// Status sent to the interface. Never contains a file path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplayStatus {
    pub enabled: bool,
    pub minutes: u32,
    pub used_bytes: u64,
    pub segment_count: usize,
    pub max_bytes: u64,
    pub visible_indicator: bool,
}

/// Checks that a requested replay window is one of the allowed minute counts.
pub fn validate_minutes(minutes: u32) -> Result<u32, FfError> {
    if ALLOWED_MINUTES.contains(&minutes) {
        Ok(minutes)
    } else {
        Err(FfError::invalid("replay duration must be 1, 2, or 5 minutes"))
    }
}

/// Checks that a segment filename is a single plain name with no traversal or separators.
pub fn validate_segment_name(file_name: &str) -> Result<(), FfError> {
    if file_name.is_empty() || file_name.len() > MAX_SEGMENT_NAME_LEN {
        return Err(FfError::invalid("invalid replay segment name"));
    }
    if file_name.starts_with('.') {
        return Err(FfError::invalid("replay segment name cannot start with a dot"));
    }
    if file_name.contains('/') || file_name.contains('\\') || file_name.contains('\0') {
        return Err(FfError::invalid("replay segment name cannot contain path separators"));
    }
    if file_name.contains("..") {
        return Err(FfError::invalid("replay segment name cannot contain parent references"));
    }
    if !file_name
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    {
        return Err(FfError::invalid("replay segment name contains unsupported characters"));
    }
    Ok(())
}

/// In-memory index of rolling replay segments. Off by default.
#[derive(Debug, Clone)]
pub struct ReplayBuffer {
    enabled: bool,
    minutes: u32,
    max_bytes: u64,
    segments: VecDeque<SegmentMeta>,
    total_bytes: u64,
}

impl Default for ReplayBuffer {
    fn default() -> Self {
        Self {
            enabled: false,
            minutes: DEFAULT_MINUTES,
            max_bytes: MAX_BUFFER_BYTES,
            segments: VecDeque::new(),
            total_bytes: 0,
        }
    }
}

impl ReplayBuffer {
    /// Creates a new replay buffer, turned off by default.
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn minutes(&self) -> u32 {
        self.minutes
    }

    pub fn window_ms(&self) -> u64 {
        u64::from(self.minutes).saturating_mul(SEGMENT_DURATION_MS)
    }

    pub fn max_bytes(&self) -> u64 {
        self.max_bytes
    }

    pub fn used_bytes(&self) -> u64 {
        self.total_bytes
    }

    pub fn segment_count(&self) -> usize {
        self.segments.len()
    }

    pub fn status(&self) -> ReplayStatus {
        ReplayStatus {
            enabled: self.enabled,
            minutes: self.minutes,
            used_bytes: self.total_bytes,
            segment_count: self.segments.len(),
            max_bytes: self.max_bytes,
            visible_indicator: self.enabled,
        }
    }

    /// Enables the buffer for the chosen window and returns any segments evicted by the limit.
    pub fn turn_on(&mut self, minutes: u32) -> Result<Vec<SegmentMeta>, FfError> {
        self.minutes = validate_minutes(minutes)?;
        self.enabled = true;
        Ok(self.evict_excess())
    }

    /// Updates the rolling window length and returns any segments evicted by shrinking it.
    pub fn set_minutes(&mut self, minutes: u32) -> Result<Vec<SegmentMeta>, FfError> {
        self.minutes = validate_minutes(minutes)?;
        Ok(self.evict_excess())
    }

    /// Disables the buffer and returns every tracked segment so its file can be deleted.
    pub fn turn_off(&mut self) -> Vec<SegmentMeta> {
        self.enabled = false;
        self.total_bytes = 0;
        self.segments.drain(..).collect()
    }

    /// Drains all tracked segments while leaving the enabled state and window unchanged.
    pub fn drain_segments(&mut self) -> Vec<SegmentMeta> {
        self.total_bytes = 0;
        self.segments.drain(..).collect()
    }

    /// Appends a new segment and returns all evicted segments exceeding the time window or disk cap.
    ///
    /// Always keeps the newest segment as long as it fits within `max_bytes` on its own.
    pub fn push_segment(&mut self, meta: SegmentMeta) -> Result<Vec<SegmentMeta>, FfError> {
        if !self.enabled {
            return Err(FfError::invalid("replay buffer is turned off"));
        }
        validate_segment_name(&meta.file_name)?;
        if meta.bytes > self.max_bytes {
            return Err(FfError::invalid("replay segment exceeds buffer size limit"));
        }
        self.segments.push_back(meta);
        Ok(self.evict_excess())
    }

    /// Captures the ordered segments and exact start/duration needed to turn them into a take.
    pub fn snapshot_for_take(&self) -> Result<ReplaySnapshot, FfError> {
        let first = self
            .segments
            .front()
            .ok_or_else(|| FfError::invalid("no replay segments are available"))?;
        let start_ms = first.start_ms;
        let mut duration_ms = 0u64;
        let mut total_bytes = 0u64;
        for seg in &self.segments {
            duration_ms = duration_ms.saturating_add(seg.duration_ms);
            total_bytes = total_bytes.saturating_add(seg.bytes);
        }
        Ok(ReplaySnapshot {
            segments: self.segments.iter().cloned().collect(),
            start_ms,
            duration_ms,
            total_bytes,
        })
    }

    fn evict_excess(&mut self) -> Vec<SegmentMeta> {
        let window_ms = self.window_ms();
        let max_bytes = u128::from(self.max_bytes);
        let mut sum_bytes: u128 = self.segments.iter().map(|s| u128::from(s.bytes)).sum();
        let mut sum_duration: u128 = self.segments.iter().map(|s| u128::from(s.duration_ms)).sum();
        let mut evicted = Vec::new();

        // Keep at least the newest segment so a long single clip that fits alone is never dropped.
        while self.segments.len() > 1 {
            let (Some(oldest), Some(newest)) = (self.segments.front(), self.segments.back()) else {
                break;
            };
            let span_ms = newest.end_ms().saturating_sub(oldest.start_ms);
            let age_ms = newest.created_at_ms.saturating_sub(oldest.created_at_ms);
            let over_time = sum_duration > u128::from(window_ms) || span_ms > window_ms || age_ms > window_ms;
            let over_bytes = sum_bytes > max_bytes;
            if !over_time && !over_bytes {
                break;
            }
            if let Some(removed) = self.segments.pop_front() {
                sum_bytes = sum_bytes.saturating_sub(u128::from(removed.bytes));
                sum_duration = sum_duration.saturating_sub(u128::from(removed.duration_ms));
                evicted.push(removed);
            }
        }

        self.total_bytes = sum_bytes.min(u128::from(u64::MAX)) as u64;
        evicted
    }
}

/// Ensures `dir` exists as a real directory (not a symlink) with owner-only permissions on Unix.
pub fn ensure_private_dir(dir: &Path) -> Result<(), FfError> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(dir)?;

    let meta = fs::symlink_metadata(dir)?;
    if meta.file_type().is_symlink() {
        return Err(FfError::invalid("replay buffer directory must not be a symlink"));
    }
    if !meta.is_dir() {
        return Err(FfError::invalid("replay buffer path is not a directory"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

/// Writes `bytes` atomically to `dir/file_name` using a private temp file, `sync_all` and rename.
pub fn write_segment_atomic(dir: &Path, file_name: &str, bytes: &[u8]) -> Result<PathBuf, FfError> {
    validate_segment_name(file_name)?;
    if bytes.len() as u64 > MAX_BUFFER_BYTES {
        return Err(FfError::invalid("replay segment exceeds buffer size limit"));
    }
    ensure_private_dir(dir)?;

    let target = dir.join(file_name);
    if let Ok(meta) = fs::symlink_metadata(&target) {
        if meta.file_type().is_symlink() {
            return Err(FfError::invalid("refusing to overwrite a symlink segment"));
        }
    }

    let temp_path = next_temp_path(dir);
    let mut file = create_private_temp(&temp_path)?;
    let write_result = (|| -> io::Result<()> {
        file.write_all(bytes)?;
        file.sync_all()
    })();
    if let Err(err) = write_result {
        drop(file);
        let _ = fs::remove_file(&temp_path);
        return Err(err.into());
    }
    drop(file);

    finish_atomic_rename(&temp_path, &target)?;
    Ok(target)
}

/// Removes every file, symlink and subdirectory inside `dir` without following symlinks or leaving `dir`.
pub fn purge_dir(dir: &Path) -> Result<usize, FfError> {
    let meta = match fs::symlink_metadata(dir) {
        Ok(meta) => meta,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(0),
        Err(err) => return Err(err.into()),
    };
    if meta.file_type().is_symlink() {
        return Err(FfError::invalid("replay buffer directory must not be a symlink"));
    }
    if !meta.is_dir() {
        return Err(FfError::invalid("replay buffer path is not a directory"));
    }
    purge_dir_inner(dir)
}

fn purge_dir_inner(dir: &Path) -> Result<usize, FfError> {
    let mut removed = 0usize;
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.parent() != Some(dir) {
            return Err(FfError::invalid("replay buffer entry escaped its directory"));
        }
        let ft = fs::symlink_metadata(&path)?.file_type();
        if ft.is_symlink() {
            remove_symlink(&path)?;
            removed += 1;
        } else if ft.is_dir() {
            removed += purge_dir_inner(&path)?;
            fs::remove_dir(&path)?;
            removed += 1;
        } else {
            fs::remove_file(&path)?;
            removed += 1;
        }
    }
    Ok(removed)
}

fn remove_symlink(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        fs::remove_file(path)
    }
    #[cfg(not(unix))]
    {
        // Directory symlinks on Windows require remove_dir; neither call deletes target contents.
        match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(_) => fs::remove_dir(path),
        }
    }
}

fn next_temp_path(dir: &Path) -> PathBuf {
    let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    dir.join(format!(".tmp-{}-{seq}", std::process::id()))
}

fn create_private_temp(temp_path: &Path) -> Result<fs::File, FfError> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    Ok(options.open(temp_path)?)
}

fn finish_atomic_rename(temp_path: &Path, target: &Path) -> Result<(), FfError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Err(err) = fs::set_permissions(temp_path, fs::Permissions::from_mode(0o600)) {
            let _ = fs::remove_file(temp_path);
            return Err(err.into());
        }
    }
    if let Err(err) = fs::rename(temp_path, target) {
        let _ = fs::remove_file(temp_path);
        return Err(err.into());
    }
    Ok(())
}

fn copy_segment_atomic(src: &Path, dst_dir: &Path, file_name: &str) -> Result<PathBuf, FfError> {
    validate_segment_name(file_name)?;
    let src_meta = fs::symlink_metadata(src)?;
    if src_meta.file_type().is_symlink() || !src_meta.is_file() {
        return Err(FfError::invalid("replay segment source must be a regular file"));
    }
    let target = dst_dir.join(file_name);
    if let Ok(meta) = fs::symlink_metadata(&target) {
        if meta.file_type().is_symlink() {
            return Err(FfError::invalid("refusing to overwrite a symlink segment"));
        }
    }

    let mut reader = fs::File::open(src)?;
    let temp_path = next_temp_path(dst_dir);
    let mut writer = create_private_temp(&temp_path)?;
    let copy_result = (|| -> io::Result<()> {
        io::copy(&mut reader, &mut writer)?;
        writer.sync_all()
    })();
    if let Err(err) = copy_result {
        drop(writer);
        let _ = fs::remove_file(&temp_path);
        return Err(err.into());
    }
    drop(writer);

    finish_atomic_rename(&temp_path, &target)?;
    Ok(target)
}

fn delete_segment_files(dir: &Path, segments: &[SegmentMeta]) {
    for seg in segments {
        if validate_segment_name(&seg.file_name).is_err() {
            continue;
        }
        let path = dir.join(&seg.file_name);
        if let Ok(meta) = fs::symlink_metadata(&path) {
            if meta.file_type().is_symlink() || meta.is_file() {
                let _ = fs::remove_file(&path);
            }
        }
    }
}

struct ReplayInner {
    buffer: Mutex<ReplayBuffer>,
    staging_dir: Mutex<Option<PathBuf>>,
}

impl Default for ReplayInner {
    fn default() -> Self {
        Self {
            buffer: Mutex::new(ReplayBuffer::default()),
            staging_dir: Mutex::new(None),
        }
    }
}

/// Shared replay buffer state managed by desktop commands.
#[derive(Clone, Default)]
pub struct ReplayState {
    inner: Arc<ReplayInner>,
}

impl ReplayState {
    /// Creates replay state bound to a dedicated private staging directory.
    pub fn with_staging_dir(dir: PathBuf) -> Self {
        Self {
            inner: Arc::new(ReplayInner {
                buffer: Mutex::new(ReplayBuffer::default()),
                staging_dir: Mutex::new(Some(dir)),
            }),
        }
    }

    /// Sets or updates the staging directory used for segment files.
    pub fn set_staging_dir(&self, dir: PathBuf) {
        let mut slot = self.inner.staging_dir.lock().unwrap_or_else(|e| e.into_inner());
        *slot = Some(dir);
    }

    fn staging_dir(&self) -> Option<PathBuf> {
        self.inner.staging_dir.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Returns the public status snapshot without exposing any filesystem path.
    pub fn status(&self) -> ReplayStatus {
        self.inner.buffer.lock().unwrap_or_else(|e| e.into_inner()).status()
    }

    /// Enables the rolling replay buffer for 1, 2, or 5 minutes.
    pub fn turn_on(&self, minutes: u32) -> Result<ReplayStatus, FfError> {
        validate_minutes(minutes)?;
        let dir = self.staging_dir();
        if let Some(ref path) = dir {
            ensure_private_dir(path)?;
        }
        let (evicted, status) = {
            let mut buffer = self.inner.buffer.lock().unwrap_or_else(|e| e.into_inner());
            let evicted = buffer.turn_on(minutes)?;
            (evicted, buffer.status())
        };
        if let Some(ref path) = dir {
            delete_segment_files(path, &evicted);
        }
        Ok(status)
    }

    /// Changes the rolling window length and removes any segment files evicted by shrinking it.
    pub fn set_minutes(&self, minutes: u32) -> Result<ReplayStatus, FfError> {
        let (evicted, status) = {
            let mut buffer = self.inner.buffer.lock().unwrap_or_else(|e| e.into_inner());
            let evicted = buffer.set_minutes(minutes)?;
            (evicted, buffer.status())
        };
        if let Some(ref path) = self.staging_dir() {
            delete_segment_files(path, &evicted);
        }
        Ok(status)
    }

    /// Turns off the buffer, deletes tracked segment files, and purges the staging directory.
    pub fn turn_off(&self) -> Result<usize, FfError> {
        let evicted = {
            let mut buffer = self.inner.buffer.lock().unwrap_or_else(|e| e.into_inner());
            buffer.turn_off()
        };
        if let Some(ref dir) = self.staging_dir() {
            delete_segment_files(dir, &evicted);
            purge_dir(dir)
        } else {
            Ok(evicted.len())
        }
    }

    /// Records a staged segment and deletes any segment files evicted by the window or disk cap.
    pub fn push_segment(&self, meta: SegmentMeta) -> Result<Vec<SegmentMeta>, FfError> {
        let evicted = {
            let mut buffer = self.inner.buffer.lock().unwrap_or_else(|e| e.into_inner());
            buffer.push_segment(meta)?
        };
        if let Some(ref dir) = self.staging_dir() {
            delete_segment_files(dir, &evicted);
        }
        Ok(evicted)
    }

    /// Atomically writes one segment into the staging directory, registers it, and evicts excess files.
    pub fn write_and_push(&self, mut meta: SegmentMeta, bytes: &[u8]) -> Result<ReplayStatus, FfError> {
        validate_segment_name(&meta.file_name)?;
        {
            let buffer = self.inner.buffer.lock().unwrap_or_else(|e| e.into_inner());
            if !buffer.is_enabled() {
                return Err(FfError::invalid("replay buffer is turned off"));
            }
            if bytes.len() as u64 > buffer.max_bytes() {
                return Err(FfError::invalid("replay segment exceeds buffer size limit"));
            }
        }
        let dir = self
            .staging_dir()
            .ok_or_else(|| FfError::invalid("replay buffer directory is not configured"))?;
        let written = write_segment_atomic(&dir, &meta.file_name, bytes)?;
        meta.bytes = bytes.len() as u64;

        let result = {
            let mut buffer = self.inner.buffer.lock().unwrap_or_else(|e| e.into_inner());
            buffer.push_segment(meta).map(|evicted| (evicted, buffer.status()))
        };
        match result {
            Ok((evicted, status)) => {
                delete_segment_files(&dir, &evicted);
                Ok(status)
            }
            Err(err) => {
                let _ = fs::remove_file(&written);
                Err(err)
            }
        }
    }

    /// Returns a snapshot of the currently buffered segments without draining them.
    pub fn snapshot_for_take(&self) -> Result<ReplaySnapshot, FfError> {
        self.inner
            .buffer
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .snapshot_for_take()
    }

    /// Copies all buffered segments atomically into `take_dir` and drains them from the buffer.
    ///
    /// Leaves the enabled state and window unchanged so new moments keep buffering.
    pub fn flush_to_take(&self, take_dir: &Path) -> Result<ReplaySnapshot, FfError> {
        let dir = self
            .staging_dir()
            .ok_or_else(|| FfError::invalid("replay buffer directory is not configured"))?;
        let snapshot = self.snapshot_for_take()?;
        ensure_private_dir(take_dir)?;

        let mut copied = Vec::with_capacity(snapshot.segments.len());
        for seg in &snapshot.segments {
            if let Err(err) = validate_segment_name(&seg.file_name) {
                for path in copied {
                    let _ = fs::remove_file(path);
                }
                return Err(err);
            }
            let src = dir.join(&seg.file_name);
            match copy_segment_atomic(&src, take_dir, &seg.file_name) {
                Ok(path) => copied.push(path),
                Err(err) => {
                    for path in copied {
                        let _ = fs::remove_file(path);
                    }
                    return Err(err);
                }
            }
        }

        let drained = {
            let mut buffer = self.inner.buffer.lock().unwrap_or_else(|e| e.into_inner());
            buffer.drain_segments()
        };
        delete_segment_files(&dir, &drained);
        Ok(snapshot)
    }

    /// Disables the buffer and deletes every file inside the staging directory (startup/exit cleanup).
    pub fn purge(&self) -> Result<usize, FfError> {
        self.turn_off()
    }
}

/// Selected audio sources for a sound-only recording.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SoundOnlyChoice {
    pub microphone: bool,
    pub computer_sound: bool,
}

/// Ensures at least one audio source is selected for a sound-only recording.
pub fn validate_sound_only(choice: &SoundOnlyChoice) -> Result<(), FfError> {
    if choice.microphone || choice.computer_sound {
        Ok(())
    } else {
        Err(FfError::invalid(
            "choose microphone, computer sound, or both for a sound-only recording",
        ))
    }
}

/// Builds a normalized `0.0..=1.0` peak envelope for showing a sound wave in the library.
///
/// Safe on empty slices, zero bar counts, non-finite samples and very large inputs.
pub fn build_sound_waveform(samples: &[f32], bars: usize) -> Vec<f32> {
    if samples.is_empty() || bars == 0 {
        return Vec::new();
    }
    let bar_count = bars.min(MAX_WAVEFORM_BARS);
    let len = samples.len();
    let step = len.div_ceil(MAX_WAVEFORM_SAMPLES).max(1);

    let mut peaks = Vec::with_capacity(bar_count);
    let mut global_max = 0.0_f32;

    for bar in 0..bar_count {
        let start = (bar as u128 * len as u128 / bar_count as u128) as usize;
        let mut end = ((bar as u128 + 1) * len as u128 / bar_count as u128) as usize;
        if end <= start {
            end = (start + 1).min(len);
        }
        let mut peak = 0.0_f32;
        let mut idx = start;
        while idx < end {
            let sample = samples[idx];
            if sample.is_finite() {
                let mag = sample.abs();
                if mag > peak {
                    peak = mag;
                }
            }
            idx = idx.saturating_add(step);
        }
        if peak > global_max {
            global_max = peak;
        }
        peaks.push(peak);
    }

    if global_max > 0.0 && global_max.is_finite() {
        for peak in &mut peaks {
            *peak = (*peak / global_max).clamp(0.0, 1.0);
        }
    }
    peaks
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seg(id: u64, start_ms: u64, duration_ms: u64, bytes: u64, created_at_ms: u64) -> SegmentMeta {
        SegmentMeta {
            id,
            file_name: format!("seg-{id}.bin"),
            start_ms,
            duration_ms,
            bytes,
            created_at_ms,
        }
    }

    #[test]
    fn replay_buffer_is_off_by_default_and_rejects_disallowed_durations() {
        let mut buffer = ReplayBuffer::new();
        assert!(!buffer.is_enabled());
        assert!(!buffer.status().visible_indicator);
        assert_eq!(buffer.max_bytes(), MAX_BUFFER_BYTES);
        assert!(buffer.push_segment(seg(1, 0, 60_000, 10, 60_000)).is_err());

        for bad in [0, 3, 4, 6, 10, 60, u32::MAX] {
            assert!(buffer.turn_on(bad).is_err(), "expected {bad} minutes to be rejected");
            assert!(!buffer.is_enabled());
        }

        for good in ALLOWED_MINUTES {
            assert!(buffer.turn_on(good).is_ok());
            assert!(buffer.is_enabled());
            assert_eq!(buffer.minutes(), good);
            assert!(buffer.status().visible_indicator);
        }
    }

    #[test]
    fn old_segments_beyond_the_selected_window_are_evicted() {
        let mut buffer = ReplayBuffer::new();
        buffer.turn_on(2).unwrap();

        assert!(buffer.push_segment(seg(1, 0, 60_000, 100, 60_000)).unwrap().is_empty());
        assert!(buffer
            .push_segment(seg(2, 60_000, 60_000, 100, 120_000))
            .unwrap()
            .is_empty());
        assert_eq!(buffer.segment_count(), 2);

        let evicted = buffer.push_segment(seg(3, 120_000, 60_000, 100, 180_000)).unwrap();
        assert_eq!(evicted.len(), 1);
        assert_eq!(evicted[0].id, 1);
        assert_eq!(buffer.segment_count(), 2);

        let shrunk = buffer.set_minutes(1).unwrap();
        assert_eq!(shrunk.len(), 1);
        assert_eq!(shrunk[0].id, 2);
        assert_eq!(buffer.segment_count(), 1);
    }

    #[test]
    fn disk_cap_evicts_oldest_segments_first_and_keeps_newest_if_it_fits_alone() {
        let mut buffer = ReplayBuffer::new();
        buffer.turn_on(5).unwrap();

        let chunk = 200 << 20;
        assert!(buffer
            .push_segment(seg(1, 0, 60_000, chunk, 60_000))
            .unwrap()
            .is_empty());
        assert!(buffer
            .push_segment(seg(2, 60_000, 60_000, chunk, 120_000))
            .unwrap()
            .is_empty());
        let evicted = buffer.push_segment(seg(3, 120_000, 60_000, chunk, 180_000)).unwrap();
        assert_eq!(evicted.len(), 1);
        assert_eq!(evicted[0].id, 1);
        assert_eq!(buffer.used_bytes(), 2 * chunk);

        let big = buffer
            .push_segment(seg(4, 180_000, 60_000, MAX_BUFFER_BYTES, 240_000))
            .unwrap();
        assert_eq!(big.iter().map(|s| s.id).collect::<Vec<_>>(), vec![2, 3]);
        assert_eq!(buffer.segment_count(), 1);
        assert_eq!(buffer.used_bytes(), MAX_BUFFER_BYTES);

        assert!(buffer
            .push_segment(seg(5, 240_000, 60_000, MAX_BUFFER_BYTES + 1, 300_000))
            .is_err());
        assert_eq!(buffer.segment_count(), 1);
    }

    #[test]
    fn snapshot_for_take_computes_exact_start_offset_and_total_duration() {
        let mut buffer = ReplayBuffer::new();
        buffer.turn_on(2).unwrap();
        assert!(buffer.snapshot_for_take().is_err());

        buffer.push_segment(seg(1, 0, 60_000, 100, 60_000)).unwrap();
        buffer.push_segment(seg(2, 60_000, 60_000, 200, 120_000)).unwrap();
        buffer.push_segment(seg(3, 120_000, 45_000, 300, 165_000)).unwrap();

        let snap = buffer.snapshot_for_take().unwrap();
        assert_eq!(snap.start_ms, 60_000);
        assert_eq!(snap.duration_ms, 105_000);
        assert_eq!(snap.total_bytes, 500);
        assert_eq!(snap.segments.iter().map(|s| s.id).collect::<Vec<_>>(), vec![2, 3]);

        let parts = snap.take_parts(TakePartKind::Screen, "replay");
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].file, "replay-2");
        assert_eq!(parts[0].start_ms, 0);
        assert_eq!(parts[1].file, "replay-3");
        assert_eq!(parts[1].start_ms, 60_000);
    }

    #[test]
    fn turning_off_and_purging_leave_zero_files_behind() {
        let temp = tempfile::tempdir().unwrap();
        let replay_dir = temp.path().join(REPLAY_DIR_NAME);
        let state = ReplayState::with_staging_dir(replay_dir.clone());

        state.turn_on(2).unwrap();
        state.write_and_push(seg(1, 0, 60_000, 0, 60_000), b"one").unwrap();
        state
            .write_and_push(seg(2, 60_000, 60_000, 0, 120_000), b"two")
            .unwrap();
        write_segment_atomic(&replay_dir, "orphan.bin", b"crash-leftover").unwrap();

        let removed = state.turn_off().unwrap();
        assert_eq!(removed, 1);
        assert!(!state.status().enabled);
        assert_eq!(state.status().segment_count, 0);
        assert_eq!(fs::read_dir(&replay_dir).unwrap().count(), 0);

        // Simulate leftovers from a previous crash cleaned up at startup.
        write_segment_atomic(&replay_dir, "stale-1.bin", b"abc").unwrap();
        write_segment_atomic(&replay_dir, "stale-2.bin", b"def").unwrap();
        let nested = replay_dir.join("nested");
        fs::create_dir(&nested).unwrap();
        fs::write(nested.join("inner.bin"), b"ghi").unwrap();

        assert_eq!(purge_dir(&replay_dir).unwrap(), 4);
        assert!(replay_dir.exists());
        assert_eq!(fs::read_dir(&replay_dir).unwrap().count(), 0);
    }

    #[cfg(unix)]
    #[test]
    fn purge_dir_never_follows_symlinks_inside_the_buffer_directory() {
        use std::os::unix::fs::symlink;

        let temp = tempfile::tempdir().unwrap();
        let replay_dir = temp.path().join(REPLAY_DIR_NAME);
        let outside_dir = temp.path().join("outside");
        ensure_private_dir(&replay_dir).unwrap();
        fs::create_dir(&outside_dir).unwrap();
        let outside_file = temp.path().join("keep.txt");
        let outside_nested = outside_dir.join("also-keep.txt");
        fs::write(&outside_file, b"precious").unwrap();
        fs::write(&outside_nested, b"precious-dir").unwrap();

        symlink(&outside_file, replay_dir.join("link-file.bin")).unwrap();
        symlink(&outside_dir, replay_dir.join("link-dir")).unwrap();
        fs::write(replay_dir.join("real.bin"), b"remove-me").unwrap();

        let removed = purge_dir(&replay_dir).unwrap();
        assert_eq!(removed, 3);
        assert_eq!(fs::read_dir(&replay_dir).unwrap().count(), 0);
        assert_eq!(fs::read(&outside_file).unwrap(), b"precious");
        assert_eq!(fs::read(&outside_nested).unwrap(), b"precious-dir");
    }

    #[test]
    fn write_segment_atomic_rejects_traversal_and_writes_private_exact_bytes() {
        let temp = tempfile::tempdir().unwrap();
        let replay_dir = temp.path().join(REPLAY_DIR_NAME);

        for bad in [
            "",
            ".",
            "..",
            ".hidden",
            "../escape.bin",
            "sub/file.bin",
            "sub\\file.bin",
            "a..b.bin",
            "bad\0name.bin",
            "space name.bin",
        ] {
            assert!(
                write_segment_atomic(&replay_dir, bad, b"x").is_err(),
                "expected {bad:?} to be rejected"
            );
        }

        let payload = b"frame-bytes-12345";
        let path = write_segment_atomic(&replay_dir, "seg-001.bin", payload).unwrap();
        assert_eq!(fs::read(&path).unwrap(), payload);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let dir_mode = fs::symlink_metadata(&replay_dir).unwrap().permissions().mode() & 0o777;
            let file_mode = fs::symlink_metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(dir_mode, 0o700);
            assert_eq!(file_mode, 0o600);
        }
    }

    #[test]
    fn replay_status_serializes_without_any_path_field() {
        let mut buffer = ReplayBuffer::new();
        buffer.turn_on(2).unwrap();
        let json = serde_json::to_value(buffer.status()).unwrap();
        let obj = json.as_object().unwrap();

        assert_eq!(obj.len(), 6);
        assert_eq!(obj.get("enabled").and_then(|v| v.as_bool()), Some(true));
        assert_eq!(obj.get("minutes").and_then(|v| v.as_u64()), Some(2));
        assert_eq!(obj.get("usedBytes").and_then(|v| v.as_u64()), Some(0));
        assert_eq!(obj.get("segmentCount").and_then(|v| v.as_u64()), Some(0));
        assert_eq!(obj.get("maxBytes").and_then(|v| v.as_u64()), Some(MAX_BUFFER_BYTES));
        assert_eq!(obj.get("visibleIndicator").and_then(|v| v.as_bool()), Some(true));
        for key in obj.keys() {
            let lower = key.to_ascii_lowercase();
            assert!(!lower.contains("path") && !lower.contains("dir") && !lower.contains("file"));
        }
    }

    #[test]
    fn flush_to_take_copies_segments_and_drains_the_replay_buffer() {
        let temp = tempfile::tempdir().unwrap();
        let replay_dir = temp.path().join(REPLAY_DIR_NAME);
        let take_dir = temp.path().join("take-1");
        let state = ReplayState::with_staging_dir(replay_dir.clone());

        state.turn_on(2).unwrap();
        state.write_and_push(seg(1, 0, 60_000, 0, 60_000), b"alpha").unwrap();
        state
            .write_and_push(seg(2, 60_000, 30_000, 0, 90_000), b"beta")
            .unwrap();

        let snap = state.flush_to_take(&take_dir).unwrap();
        assert_eq!(snap.start_ms, 0);
        assert_eq!(snap.duration_ms, 90_000);
        assert_eq!(fs::read(take_dir.join("seg-1.bin")).unwrap(), b"alpha");
        assert_eq!(fs::read(take_dir.join("seg-2.bin")).unwrap(), b"beta");
        assert!(state.status().enabled);
        assert_eq!(state.status().segment_count, 0);
        assert_eq!(fs::read_dir(&replay_dir).unwrap().count(), 0);
    }

    #[test]
    fn sound_only_validation_requires_at_least_one_source() {
        assert!(validate_sound_only(&SoundOnlyChoice {
            microphone: false,
            computer_sound: false,
        })
        .is_err());
        assert!(validate_sound_only(&SoundOnlyChoice {
            microphone: true,
            computer_sound: false,
        })
        .is_ok());
        assert!(validate_sound_only(&SoundOnlyChoice {
            microphone: false,
            computer_sound: true,
        })
        .is_ok());
        assert!(validate_sound_only(&SoundOnlyChoice {
            microphone: true,
            computer_sound: true,
        })
        .is_ok());
    }

    #[test]
    fn sound_waveform_normalizes_peaks_and_handles_edge_inputs() {
        assert!(build_sound_waveform(&[], 16).is_empty());
        assert!(build_sound_waveform(&[0.5, -0.5], 0).is_empty());

        let non_finite = build_sound_waveform(&[f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0.0], 2);
        assert_eq!(non_finite, vec![0.0, 0.0]);

        let mixed = build_sound_waveform(&[0.0, f32::NAN, -0.5, f32::INFINITY, 2.0, -1.0], 3);
        assert_eq!(mixed.len(), 3);
        assert_eq!(mixed, vec![0.0, 0.25, 1.0]);

        let capped = build_sound_waveform(&[0.2, 0.8], MAX_WAVEFORM_BARS + 500);
        assert_eq!(capped.len(), MAX_WAVEFORM_BARS);
        assert!(capped.iter().all(|v| v.is_finite() && (0.0..=1.0).contains(v)));
    }
}
