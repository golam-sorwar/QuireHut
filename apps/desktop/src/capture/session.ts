/** One screen-recording session shared by every Capture view and the floating bar. */
import { computed, ref, watch, type ComputedRef, type Ref } from 'vue';
import { native, nativeCaptureController, nativeCaptureSync, nativeCaptureVisibility } from '@/lib/bridge';
import {
  application,
  createRecorder,
  presetById,
  registerCaptureOwner,
  support,
  webview,
  wholeMilliseconds,
  type Host,
  type RecordingPreset,
  type RecordingPresetId,
  type RecordingState,
  type Sink,
} from '@/lib/capture';
import { notify, watchLeaveWork } from '@/lib/store';

export interface CaptureSession {
  host: Host;
  sink: Sink;
  recorder: ReturnType<typeof createRecorder>;
  rec: RecordingState;
  presetId: Ref<RecordingPresetId>;
  activePreset: ComputedRef<RecordingPreset>;
  recordFit: Ref<'fit' | 'fill'>;
  microphone: Ref<boolean>;
  computer: Ref<boolean>;
  onlyArea: Ref<boolean>;
  recordCountdown: Ref<number>;
  timedStopSeconds: Ref<number>;
  useFloatingController: Ref<boolean>;
  minimizeOnRecord: Ref<boolean>;
  recordingSaved: Ref<boolean>;
  running: ComputedRef<boolean>;
  dropping: Ref<boolean>;
  pushControllerSync(): Promise<void>;
  start(): void;
  cancelRecording(): void;
  dropRecording(): void;
  handleAction(action: string): boolean;
  connect(): void;
  dispose(): void;
}

const OWNER = 'capture-session';
let current: CaptureSession | null = null;
let reconnect: (() => void) | null = null;

/** Returns the shared recording session, replacing it only when a different host or sink is supplied. */
export function useCaptureSession(host?: Host, sink?: Sink): CaptureSession {
  if (!current || (host && host !== current.host) || (sink && sink !== current.sink)) {
    current?.dispose();
    current = createCaptureSession(host ?? webview(), sink ?? application);
  }
  reconnect?.();
  return current;
}

function createCaptureSession(host: Host, sink: Sink): CaptureSession {
  const can = support(host);
  const recorder = createRecorder(host, sink);
  const rec = recorder.state;
  const presetId = ref<RecordingPresetId>('everyday');
  const activePreset = computed(() => presetById(presetId.value));
  const recordFit = ref<'fit' | 'fill'>('fit');
  const microphone = ref(false);
  const computer = ref(false);
  const onlyArea = ref(false);
  const recordCountdown = ref(0);
  const timedStopSeconds = ref(0);
  const useFloatingController = ref(true);
  const minimizeOnRecord = ref(false);
  const recordingSaved = ref(false);
  const dropping = ref(false);
  const running = computed(() =>
    ['asking', 'choosing', 'countdown', 'starting', 'recording', 'paused', 'saving'].includes(rec.phase),
  );

  let timer = 0;
  let syncBroken = false;
  let stopOwner: (() => void) | undefined;

  async function pushControllerSync(): Promise<void> {
    if (!native) return;
    const ok = await nativeCaptureSync({
      sessionId: rec.sessionId,
      phase: rec.phase,
      elapsedMs: wholeMilliseconds(rec.elapsed),
      bytes: rec.bytes,
      micOn: rec.microphone,
      micMuted: rec.micMuted,
      computerAudio: rec.computer,
      cameraOn: false,
      drawMode: false,
      sourceLabel: onlyArea.value ? 'Selected area' : 'Screen or window',
      controllerOpen: useFloatingController.value,
      excludedFromCapture: false,
    });
    if (!ok && !syncBroken && (rec.phase === 'recording' || rec.phase === 'paused')) {
      syncBroken = true;
      await nativeCaptureVisibility(true);
      notify('Recording controls', 'The recording bar could not be updated. Use this window to stop.');
    } else if (ok) {
      syncBroken = false;
    }
  }

  function cancelRecording(): void {
    if (rec.phase === 'recording' || rec.phase === 'paused') dropping.value = true;
    else void recorder.cancel();
  }

  function dropRecording(): void {
    dropping.value = false;
    void recorder.cancel();
  }

  function start(): void {
    recordingSaved.value = false;
    void recorder.start({
      microphone: microphone.value && !can.microphone,
      computer: computer.value && !can.sound,
      area: onlyArea.value && !can.area,
      countdownSeconds: recordCountdown.value,
      videoBitsPerSecond: activePreset.value.videoBitsPerSecond,
      maxDurationSeconds: timedStopSeconds.value,
      preset: activePreset.value,
      fit: recordFit.value,
      label: `${activePreset.value.name} recording`,
    });
  }

  function handleAction(action: string): boolean {
    if (action === 'toggle-pause') {
      if (rec.phase === 'recording') recorder.pause();
      else if (rec.phase === 'paused') recorder.resume();
      else return false;
    } else if (action === 'pause') {
      recorder.pause();
    } else if (action === 'resume') {
      recorder.resume();
    } else if (action === 'stop') {
      void recorder.stop();
    } else if (action === 'discard') {
      dropRecording();
    } else if (action === 'toggle-mic') {
      recorder.toggleMicMute();
      void pushControllerSync();
    } else if (action === 'bookmark') {
      recorder.addBookmark();
    } else if (action === 'toggle-recording') {
      if (rec.phase === 'countdown') void recorder.cancel();
      else if (rec.phase === 'recording' || rec.phase === 'paused') void recorder.stop();
      else return false;
    } else {
      return false;
    }
    return true;
  }

  function bindOwner(force = false): void {
    if (!running.value) {
      stopOwner?.();
      stopOwner = undefined;
      return;
    }
    if (stopOwner && !force) return;
    stopOwner?.();
    stopOwner = registerCaptureOwner(OWNER, (action) => handleAction(action), {
      session: () => rec.sessionId,
      live: () => running.value,
      visible: () => false,
    });
  }

  const stopLeave = watchLeaveWork(OWNER, () => running.value || (rec.phase === 'done' && !recordingSaved.value));

  const stopPhase = watch(
    () => rec.phase,
    (phase, prev) => {
      clearInterval(timer);
      if (phase !== 'recording' && phase !== 'paused') dropping.value = false;
      bindOwner();
      if (phase === 'recording') {
        timer = window.setInterval(() => {
          recorder.tick();
          void pushControllerSync();
        }, 250);
        if (useFloatingController.value && native) {
          void nativeCaptureController(true).then((opened) => {
            // Only minimize after the floating controller is confirmed open so a stop control stays reachable.
            if (opened && minimizeOnRecord.value && prev === 'starting') {
              void nativeCaptureVisibility(false);
            }
          });
        }
      }
      if (phase === 'recoverable' && native) {
        void nativeCaptureController(false);
        if (minimizeOnRecord.value) void nativeCaptureVisibility(true);
      }
      if (phase === 'done' && prev === 'saving' && rec.result && rec.take === rec.result.take) {
        if (native) {
          void nativeCaptureController(false);
          if (minimizeOnRecord.value) void nativeCaptureVisibility(true);
        }
        if (sink.meta) {
          void sink
            .meta(rec.result.take, {
              durationMs: Math.round(rec.elapsed),
              width: rec.actual?.width,
              height: rec.actual?.height,
              bookmarks: [...rec.bookmarks],
              label: `${activePreset.value.name} recording`,
            })
            .catch(() => notify('Recording details', 'The recording is kept. Its marks could not be saved.'));
        }
      } else if (phase === 'done' && native) {
        void nativeCaptureController(false);
        if (minimizeOnRecord.value) void nativeCaptureVisibility(true);
      }
      if (phase === 'idle' && native) {
        void nativeCaptureController(false);
        if (minimizeOnRecord.value) void nativeCaptureVisibility(true);
      }
      void pushControllerSync();
    },
  );

  const session: CaptureSession = {
    host,
    sink,
    recorder,
    rec,
    presetId,
    activePreset,
    recordFit,
    microphone,
    computer,
    onlyArea,
    recordCountdown,
    timedStopSeconds,
    useFloatingController,
    minimizeOnRecord,
    recordingSaved,
    running,
    dropping,
    pushControllerSync,
    start,
    cancelRecording,
    dropRecording,
    handleAction,
    connect: () => bindOwner(true),
    dispose() {
      stopPhase();
      stopLeave();
      clearInterval(timer);
      stopOwner?.();
      stopOwner = undefined;
      syncBroken = false;
      if (running.value) void recorder.cancel();
      else recorder.reset();
    },
  };
  reconnect = () => bindOwner(true);
  return session;
}
