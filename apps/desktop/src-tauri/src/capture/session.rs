//! Shared capture session state and the only owner of a native recording.
use super::engine::{current, Engine, Running};
use ff_broker::Broker;
use ff_core::capture::{CaptureAbilities, RecordAsk, RecordState};
use ff_core::{FfError, Result};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};

/// Authoritative capture session snapshot shared across the main window, floating controller,
/// native menu bar and system tray.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureSessionState {
    #[serde(default)]
    pub session_id: String,
    pub phase: String,
    pub elapsed_ms: u64,
    pub bytes: u64,
    pub mic_on: bool,
    pub mic_muted: bool,
    pub computer_audio: String,
    pub camera_on: bool,
    pub draw_mode: bool,
    pub source_label: String,
    pub controller_open: bool,
    pub excluded_from_capture: bool,
    #[serde(default)]
    pub protection_applied: bool,
}

struct Active {
    take: String,
    running: Box<dyn Running>,
}

pub struct CaptureSession {
    pub state: Mutex<CaptureSessionState>,
    recording: Mutex<Option<Active>>,
    engine: Arc<dyn Engine>,
}

impl Default for CaptureSession {
    fn default() -> Self {
        Self::with_engine(current())
    }
}

impl CaptureSession {
    pub fn with_engine(engine: Arc<dyn Engine>) -> Self {
        Self {
            state: Mutex::new(CaptureSessionState::default()),
            recording: Mutex::new(None),
            engine,
        }
    }

    pub(super) fn engine(&self) -> Arc<dyn Engine> {
        self.engine.clone()
    }

    pub fn abilities(&self) -> CaptureAbilities {
        self.engine().abilities()
    }

    pub fn is_recording(&self) -> bool {
        self.recording_take().is_some()
    }

    pub fn recording_take(&self) -> Option<String> {
        self.recording
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .map(|active| active.take.clone())
    }

    pub fn recording_state(&self) -> Option<RecordState> {
        self.recording
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .map(|active| active.running.state())
    }

    /// Returns the authoritative snapshot, refreshing the live numbers from the running take.
    pub fn snapshot(&self) -> CaptureSessionState {
        let live = self
            .recording
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .map(|active| (active.take.clone(), active.running.state()));
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((take, live)) = live {
            state.session_id = take;
            if !live.phase.is_empty() {
                state.phase = live.phase;
            }
            state.elapsed_ms = live.elapsed_ms;
            state.bytes = live.bytes;
        }
        state.clone()
    }

    fn publish(&self, mutate: impl FnOnce(&mut CaptureSessionState)) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        mutate(&mut state);
    }

    /// Begins one recording. A second start is refused while one is running.
    pub fn start_recording(
        &self,
        broker: &Broker,
        ask: &RecordAsk,
        label: Option<String>,
    ) -> Result<CaptureSessionState> {
        let mut slot = self.recording.lock().unwrap_or_else(|e| e.into_inner());
        if slot.is_some() {
            return Err(FfError::invalid("a recording is already running"));
        }
        ask.check()?;
        let engine = self.engine();
        let (take, folder) = broker.begin_native_take("mp4", label)?;
        let running = match engine.record(ask, &folder) {
            Ok(running) => running,
            Err(error) => {
                let drop = serde_json::json!({"step":"drop","take":take,"release":true});
                let _ = broker.take(&drop.to_string(), &[]);
                return Err(error);
            }
        };
        *slot = Some(Active {
            take: take.clone(),
            running,
        });
        drop(slot);
        let snapshot = self.snapshot();
        self.publish(|state| {
            *state = CaptureSessionState {
                session_id: take,
                phase: "recording".into(),
                elapsed_ms: 0,
                bytes: 0,
                mic_on: ask.microphone,
                mic_muted: false,
                computer_audio: if ask.computer_sound { "on".into() } else { "off".into() },
                camera_on: ask.camera,
                draw_mode: false,
                source_label: if ask.area.is_some() {
                    "Selected area".into()
                } else {
                    "Screen or window".into()
                },
                controller_open: snapshot.controller_open,
                excluded_from_capture: false,
                protection_applied: snapshot.protection_applied,
            };
        });
        Ok(self.snapshot())
    }

    pub fn pause_recording(&self, on: bool) -> Result<()> {
        let mut slot = self.recording.lock().unwrap_or_else(|e| e.into_inner());
        let active = slot
            .as_mut()
            .ok_or_else(|| FfError::invalid("no recording is running"))?;
        active.running.pause(on)?;
        let live = active.running.state();
        let take = active.take.clone();
        drop(slot);
        self.publish(|state| {
            state.session_id = take;
            state.phase = if on { "paused".into() } else { "recording".into() };
            state.elapsed_ms = live.elapsed_ms;
            state.bytes = live.bytes;
        });
        Ok(())
    }

    pub fn mute_recording(&self, on: bool) -> Result<()> {
        let mut slot = self.recording.lock().unwrap_or_else(|e| e.into_inner());
        let active = slot
            .as_mut()
            .ok_or_else(|| FfError::invalid("no recording is running"))?;
        active.running.mute(on)?;
        drop(slot);
        self.publish(|state| state.mic_muted = on);
        Ok(())
    }

    /// Stops the live take, seals it in the broker and returns the kept take reply.
    pub fn stop_recording(&self, broker: &Broker) -> Result<serde_json::Value> {
        let mut slot = self.recording.lock().unwrap_or_else(|e| e.into_inner());
        let active = slot.take().ok_or_else(|| FfError::invalid("no recording is running"))?;
        let live = active.running.state();
        let parts = match active.running.stop() {
            Ok(parts) => parts,
            Err(error) => {
                self.publish(|state| state.phase = "recoverable".into());
                return Err(error);
            }
        };
        let result = broker.finish_native_take(&active.take, parts);
        match result {
            Ok(value) => {
                let bytes = value["bytes"].as_u64().unwrap_or(live.bytes);
                self.publish(|state| {
                    state.phase = "done".into();
                    state.elapsed_ms = live.elapsed_ms;
                    state.bytes = bytes;
                });
                drop(slot);
                Ok(value)
            }
            Err(error) => {
                self.publish(|state| state.phase = "recoverable".into());
                return Err(error);
            }
        }
    }

    /// Discards the live take and its folder. Nothing is left behind.
    pub fn cancel_recording(&self, broker: &Broker) -> Result<()> {
        let mut slot = self.recording.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(active) = slot.take() {
            let take = active.take;
            active.running.cancel();
            let drop = serde_json::json!({"step":"drop","take":take,"release":true});
            let _ = broker.take(&drop.to_string(), &[]);
        }
        drop(slot);
        self.publish(|state| {
            let controller_open = state.controller_open;
            let protection_applied = state.protection_applied;
            *state = CaptureSessionState {
                phase: "idle".into(),
                controller_open,
                protection_applied,
                ..CaptureSessionState::default()
            };
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture::fake::Fake;
    use ff_broker::{Event, Places, Shell};
    use ff_core::capture::{RecordAsk, TakePartKind};
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    struct Desk;
    impl Shell for Desk {
        fn pick_files(&self, _: bool, _: &[&str]) -> Vec<PathBuf> {
            Vec::new()
        }
        fn pick_folder(&self) -> Option<PathBuf> {
            None
        }
        fn pick_save(&self, _: &str) -> Option<PathBuf> {
            None
        }
        fn open(&self, _: &Path) -> std::io::Result<()> {
            Ok(())
        }
        fn reveal(&self, _: &Path) -> std::io::Result<()> {
            Ok(())
        }
        fn open_website(&self) -> std::io::Result<()> {
            Ok(())
        }
        fn clipboard_image(&self) -> Option<(u32, u32, Vec<u8>)> {
            None
        }
        fn emit(&self, _: Event) {}
    }

    struct App {
        dir: tempfile::TempDir,
        broker: Arc<Broker>,
        session: CaptureSession,
    }

    impl App {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let broker = Broker::new(
                Arc::new(Desk),
                Places {
                    worker: Path::new(env!("CARGO_MANIFEST_DIR"))
                        .join("../../../target/debug")
                        .join(format!("quirehut-worker{}", std::env::consts::EXE_SUFFIX)),
                    config: dir.path().join("config"),
                    cache: dir.path().join("cache"),
                    version: "test".into(),
                },
            )
            .unwrap();
            let session = CaptureSession::with_engine(Arc::new(Fake));
            Self { dir, broker, session }
        }

        fn folder(&self, take: &str) -> PathBuf {
            self.dir.path().join("cache/captures").join(format!("take-{take}"))
        }

        fn listed(&self, take: &str) -> Option<serde_json::Value> {
            let list = self
                .broker
                .take(&serde_json::json!({"step":"list"}).to_string(), &[])
                .unwrap();
            list.as_array()
                .unwrap()
                .iter()
                .find(|entry| entry["take"] == take)
                .cloned()
        }
    }

    #[test]
    fn fractional_elapsed_ms_is_rejected_and_a_whole_number_is_kept() {
        assert!(serde_json::from_str::<CaptureSessionState>(r#"{"elapsedMs": 1.5}"#).is_err());
        assert!(serde_json::from_str::<CaptureSessionState>(r#"{"elapsedMs": -1}"#).is_err());
        let kept: CaptureSessionState = serde_json::from_str(
            r#"{"sessionId":"s","phase":"recording","elapsedMs":1500,"bytes":12,"micOn":true,"micMuted":false,"computerAudio":"off","cameraOn":false,"drawMode":false,"sourceLabel":"Window","controllerOpen":true,"excludedFromCapture":false}"#,
        )
        .unwrap();
        assert_eq!(kept.elapsed_ms, 1500);
        assert_eq!(kept.phase, "recording");
    }

    #[test]
    fn the_fake_engine_makes_a_take_through_start_pause_resume_and_stop() {
        let app = App::new();
        let ask = RecordAsk {
            microphone: true,
            computer_sound: true,
            countdown: 0,
            ..RecordAsk::default()
        };
        let started = app
            .session
            .start_recording(&app.broker, &ask, Some("Fake".into()))
            .unwrap();
        assert_eq!(started.phase, "recording");
        let take = started.session_id.clone();
        assert!(!take.is_empty());
        std::thread::sleep(Duration::from_millis(40));

        app.session.pause_recording(true).unwrap();
        let paused = app.session.recording_state().unwrap();
        assert_eq!(paused.phase, "paused");
        assert_eq!(app.session.snapshot().phase, "paused");
        std::thread::sleep(Duration::from_millis(40));
        assert_eq!(app.session.recording_state().unwrap().elapsed_ms, paused.elapsed_ms);

        app.session.pause_recording(false).unwrap();
        assert_eq!(app.session.snapshot().phase, "recording");
        std::thread::sleep(Duration::from_millis(40));

        let result = app.session.stop_recording(&app.broker).unwrap();
        assert_eq!(result["take"], take);
        assert!(!app.session.is_recording());
        assert_eq!(app.session.snapshot().phase, "done");

        let folder = app.folder(&take);
        assert!(folder.join("Screen recording.mp4").is_file());
        assert!(folder.join("microphone.wav").is_file());
        assert!(folder.join("computer.wav").is_file());
        assert!(folder.join("pointer.json").is_file());
        let main = std::fs::read(folder.join("Screen recording.mp4")).unwrap();
        assert!(main.len() > 128);
        assert_eq!(main.get(4..8), Some(&b"ftyp"[..]));
        let pointer: Vec<serde_json::Value> =
            serde_json::from_slice(&std::fs::read(folder.join("pointer.json")).unwrap()).unwrap();
        assert!(pointer.iter().any(|p| p["pressed"] == true));

        let entry = app.listed(&take).unwrap();
        let kinds: Vec<&str> = entry["parts"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|part| part["kind"].as_str())
            .collect();
        for kind in ["screen", "microphone", "computer", "pointer"] {
            assert!(kinds.contains(&kind), "{kind}");
        }
    }

    #[test]
    fn a_second_start_is_refused_while_a_recording_runs() {
        let app = App::new();
        let ask = RecordAsk::default();
        app.session.start_recording(&app.broker, &ask, None).unwrap();
        let err = app.session.start_recording(&app.broker, &ask, None).unwrap_err();
        assert!(err.to_string().contains("already running"));
        let take = app.session.recording_take().unwrap();
        app.session.cancel_recording(&app.broker).unwrap();
        assert!(!app.folder(&take).exists());
    }

    #[test]
    fn a_cancel_leaves_no_take() {
        let app = App::new();
        let ask = RecordAsk {
            microphone: true,
            countdown: 0,
            ..RecordAsk::default()
        };
        let started = app.session.start_recording(&app.broker, &ask, None).unwrap();
        let take = started.session_id;
        assert!(app.listed(&take).is_some());
        app.session.cancel_recording(&app.broker).unwrap();
        assert!(!app.session.is_recording());
        assert!(app.listed(&take).is_none());
        assert!(!app.folder(&take).exists());
        assert_eq!(app.session.snapshot().phase, "idle");
    }

    #[test]
    fn the_fake_take_parts_are_typed() {
        let app = App::new();
        let ask = RecordAsk {
            microphone: true,
            computer_sound: true,
            countdown: 0,
            ..RecordAsk::default()
        };
        let started = app.session.start_recording(&app.broker, &ask, None).unwrap();
        let take = started.session_id;
        let result = app.session.stop_recording(&app.broker).unwrap();
        assert_eq!(result["take"], take);
        let entry = app.listed(&take).unwrap();
        let parts: Vec<ff_core::capture::TakePart> = serde_json::from_value(entry["parts"].clone()).unwrap();
        assert!(parts.iter().any(|p| p.kind == TakePartKind::Screen));
        assert!(parts.iter().any(|p| p.kind == TakePartKind::Microphone));
        assert!(parts.iter().any(|p| p.kind == TakePartKind::Computer));
    }
}
