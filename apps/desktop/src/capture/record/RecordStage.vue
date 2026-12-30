<script setup lang="ts">
import { computed, onMounted, ref, useTemplateRef, watch } from 'vue';
import type { Area } from '@/bindings/Area';
import type { OpenedFile } from '@/bindings/OpenedFile';
import AreaDraw from '@/components/AreaDraw.vue';
import { application, duration, type Host, type Sink } from '@/lib/capture';
import { mediaUrl } from '@/lib/clip';
import RecordingTime from '../ui/RecordingTime.vue';
import SoundMeter from '../ui/SoundMeter.vue';
import { bytes } from '@/lib/format';
import { notify, openTool, tabs } from '@/lib/store';
import { useCaptureSession } from '../session';
import type { CaptureTakes } from '../takes';

type Can = { picture: string; record: string; microphone: string; sound: string; area: string };

const props = defineProps<{
  id: string;
  host?: Host;
  sink?: Sink;
  can: Can;
  takes: CaptureTakes;
}>();
const emit = defineEmits<{ 'record-mode': [] }>();

const takes = props.takes;
const { savingTakes, saveTake, copyTake, askDiscard } = takes;
const handed = takes.handed;
const sink = props.sink ?? application;

/* ── Recording mode ── */

const session = useCaptureSession(props.host, props.sink);
const { recorder, rec, activePreset, recordingSaved, running } = session;
const playbackVideo = useTemplateRef<HTMLVideoElement>('playbackVideo');
const videoArea = ref<Area | null>(null);
const unplayable = ref(false);
/** Marks and size of a reopened take. Absent while the result is the recording that just finished. */
const viewed = ref<{
  take: string;
  bookmarks: number[];
  durationMs: number;
  width: number;
  height: number;
  label: string;
} | null>(null);
/** Marks shown with the recording on screen. A reopened take keeps the marks it was saved with. */
const shownMarks = computed(() =>
  viewed.value && rec.result && viewed.value.take === rec.result.take ? viewed.value.bookmarks : rec.bookmarks,
);

const sound = computed(() => {
  if (rec.phase === 'idle' || rec.phase === 'asking') return null;
  const over = rec.phase === 'saving' || rec.phase === 'done';
  const data = rec.phase === 'recording' || rec.phase === 'paused';
  const computerSound = {
    off: 'off',
    on: over ? 'recorded' : data ? 'being recorded' : 'shared',
    missing: over
      ? 'not recorded'
      : 'not being recorded. The choice came without sound: share a whole screen and turn on its sound option',
  }[rec.computer];
  const micLabel = !rec.microphone ? 'off' : rec.micMuted ? 'muted' : 'on';
  return { computerSound, microphone: micLabel, missing: rec.computer === 'missing' };
});

const says = computed(
  () =>
    ({
      idle: 'Nothing is being recorded.',
      asking: 'Waiting for you to choose what to share…',
      choosing: 'Choose the area to record.',
      countdown: `Starting in ${rec.countdown} s…`,
      starting: 'Starting…',
      recording: 'Recording',
      paused: 'Paused',
      saving: 'Finishing the recording…',
      done: 'Recorded',
      recoverable: 'The recording needs attention',
    })[rec.phase],
);

function cancelRecording() {
  session.cancelRecording();
}
const pushControllerSync = () => session.pushControllerSync();

function seekBookmark(ms: number) {
  if (playbackVideo.value) {
    playbackVideo.value.currentTime = Math.max(0, ms / 1000);
  }
}

function rememberRecording() {
  const result = rec.result;
  if (!result || rec.take !== result.take) return;
  takes.registerTake({
    take: result.take,
    kind: 'recording',
    file: result.file,
    status: recordingSaved.value ? 'saved' : 'unsaved',
    createdAt: Date.now(),
    width: rec.actual?.width,
    height: rec.actual?.height,
    durationMs: Math.round(rec.elapsed),
    bytes: rec.bytes,
    label: `${activePreset.value.name} recording`,
    bookmarks: [...rec.bookmarks],
  });
}

watch(
  () => rec.phase,
  (phase, prev) => {
    if (phase === 'recoverable') void takes.refreshStorage();
    if (phase === 'done' && prev === 'saving' && rec.result && rec.take === rec.result.take) {
      viewed.value = null;
      rememberRecording();
    }
    const tab = tabs.find((t) => t.id === props.id);
    if (tab) {
      tab.title = phase === 'recording' ? '● Recording' : phase === 'paused' ? 'Recording paused' : 'Capture & Record';
    }
  },
  { immediate: true },
);

function record() {
  const last = rec.result?.take;
  const lastWasSaved = recordingSaved.value;
  unplayable.value = false;
  videoArea.value = null;
  session.start();
  // Only drop a previous take automatically if it was already saved and not handed to another tool.
  if (last && lastWasSaved && !handed.has(last)) {
    const idx = takes.sessionTakes.findIndex((t) => t.take === last);
    if (idx >= 0) takes.sessionTakes.splice(idx, 1);
    void sink.drop(last).catch(() => undefined);
  }
}

function handOn(tool: 'convert-video' | 'repair-media', values: Record<string, string> = {}) {
  if (!rec.result) return;
  handed.add(rec.result.take);
  openTool(tool, [rec.result.file], values);
}

const middle = ([w, h]: [number, number]): Area => ({
  x: Math.round(w / 4),
  y: Math.round(h / 4),
  w: Math.max(1, Math.round(w / 2)),
  h: Math.max(1, Math.round(h / 2)),
});

async function discardRecording() {
  const take = rec.result?.take;
  const handedOut = !!take && handed.has(take);
  const pending = takes.prepareDiscard();
  if (pending) await pending;
  if (take) {
    const idx = takes.sessionTakes.findIndex((t) => t.take === take);
    if (idx >= 0) takes.sessionTakes.splice(idx, 1);
  }
  if (rec.result && handedOut) recorder.reset();
  else {
    await recorder.cancel();
    if (take && !handedOut) takes.offerUndo(take, 'Recording discarded. It will be removed in 10 seconds.');
  }
  void takes.refreshStorage();
}

function showRecording(
  take: string,
  file: OpenedFile,
  saved: boolean,
  details?: { bookmarks?: number[]; durationMs?: number; width?: number; height?: number; label?: string },
) {
  if (running.value) {
    notify('Still recording', 'Stop the current recording before opening another. This one stays in Recent captures.');
    return;
  }
  // The recorder's own result already holds its marks. A different take must not inherit them.
  viewed.value =
    rec.take === take
      ? null
      : {
          take,
          bookmarks: details?.bookmarks ?? [],
          durationMs: details?.durationMs ?? 0,
          width: details?.width ?? 0,
          height: details?.height ?? 0,
          label: details?.label ?? 'Recording',
        };
  rec.result = { take, file };
  rec.phase = 'done';
  recordingSaved.value = saved;
  emit('record-mode');
}

onMounted(() => {
  if (rec.phase === 'done' && rec.result && rec.take === rec.result.take) rememberRecording();
});

defineExpose({ record, showRecording });
</script>

<template>
  <div class="stack scroll fill" data-testid="screen-section">
    <p v-if="can.record" class="note warn" data-testid="record-unavailable">{{ can.record }}</p>

    <div class="status-bar" data-testid="recording-state" :data-phase="rec.phase">
      <div class="row">
        <span v-if="rec.phase === 'recording' || rec.phase === 'paused'" class="dot" :class="rec.phase" aria-hidden="true" />
        <strong role="status">{{ says }}</strong>
        <RecordingTime
          v-if="['recording', 'paused', 'saving', 'done'].includes(rec.phase)"
          :ms="rec.elapsed"
          data-testid="recording-timer"
        />
        <span v-if="rec.bytes" class="muted num">{{ bytes(rec.bytes) }}</span>
        <span v-if="rec.bookmarks.length" class="muted num">
          · {{ rec.bookmarks.length }} mark{{ rec.bookmarks.length === 1 ? '' : 's' }}
        </span>
      </div>
      <div v-if="running" class="row">
        <button
          v-if="rec.microphone && (rec.phase === 'recording' || rec.phase === 'paused')"
          type="button"
          class="btn"
          :aria-pressed="!rec.micMuted"
          @click="
            recorder.toggleMicMute();
            pushControllerSync();
          "
        >
          {{ rec.micMuted ? 'Unmute mic' : 'Mute mic' }}
        </button>
        <button
          v-if="rec.phase === 'recording' || rec.phase === 'paused'"
          type="button"
          class="btn"
          @click="recorder.addBookmark()"
        >
          Add bookmark
        </button>
        <button v-if="rec.phase === 'recording'" type="button" class="btn" data-testid="record-pause" @click="recorder.pause">
          Pause
        </button>
        <button v-if="rec.phase === 'paused'" type="button" class="btn" data-testid="record-resume" @click="recorder.resume">
          Resume
        </button>
        <button
          v-if="rec.phase === 'recording' || rec.phase === 'paused'"
          type="button"
          class="btn danger"
          data-testid="record-stop"
          @click="recorder.stop"
        >
          Stop
        </button>
        <button
          v-if="rec.phase !== 'saving'"
          type="button"
          class="btn quiet"
          data-testid="record-cancel"
          @click="cancelRecording"
        >
          Cancel
        </button>
      </div>
      <div v-else-if="rec.phase === 'recoverable'" class="row">
        <button type="button" class="btn" data-testid="record-retry" @click="recorder.retry()">Try again</button>
        <button type="button" class="btn quiet" @click="askDiscard(rec.take)">Discard</button>
      </div>
    </div>

    <div v-if="!running && (rec.phase === 'idle' || rec.phase === 'done')" class="row">
      <button type="button" class="btn" data-testid="record-start" :disabled="!!can.record" @click="record">
        Start recording
      </button>
    </div>

    <div v-if="rec.phase === 'recording' || rec.phase === 'paused'" class="row meter-row" data-testid="recording-meter">
      <SoundMeter :active="true" :stream="rec.live" label="Recording sound" />
      <span class="muted small">
        {{ rec.microphone ? (rec.micMuted ? 'Microphone muted' : 'Microphone on') : 'Microphone off' }}
        <template v-if="rec.computer === 'on'"> · Computer sound on</template>
      </span>
    </div>

    <p v-if="sound" class="muted" :class="{ 'note warn': sound.missing }" role="status" data-testid="recording-sound">
      Computer sound: {{ sound.computerSound }} · Microphone: {{ sound.microphone }}
    </p>
    <p v-if="rec.problem" class="note bad" role="alert" data-testid="recording-problem">{{ rec.problem }}</p>
    <p v-if="rec.note" class="note warn" role="alert" data-testid="recording-note">{{ rec.note }}</p>

    <template v-if="rec.phase === 'choosing' && rec.live && rec.size">
      <p class="muted">Nothing is recorded yet. Drag over the picture, or use the middle and adjust it.</p>
      <div class="row">
        <button type="button" class="btn" :disabled="!videoArea" @click="videoArea && recorder.choose(videoArea)">
          Record this area
        </button>
        <button type="button" class="btn" @click="videoArea = middle(rec.size)">Use the middle</button>
      </div>
      <div class="chooser">
        <video :srcObject.prop="rec.live" autoplay muted playsinline aria-label="The shared screen" />
        <AreaDraw v-model="videoArea" :size="rec.size" label="Area to record" />
      </div>
    </template>

    <video
      v-else-if="rec.live"
      class="film"
      :srcObject.prop="rec.live"
      autoplay
      muted
      playsinline
      aria-label="What is recorded"
    />

    <template v-else-if="rec.result">
      <p v-if="unplayable" class="note" data-testid="recording-unplayable">
        This window can’t play it here. Save it and open it in your video player. Repair it before you trim or convert it.
      </p>
      <video
        v-else
        ref="playbackVideo"
        class="film"
        :src="mediaUrl(rec.result.file.handle)"
        controls
        preload="metadata"
        aria-label="The recording"
        @error="unplayable = true"
      />
      <p v-if="rec.actual" class="muted small num" data-testid="recording-actual">
        Actual: {{ rec.actual.width }} × {{ rec.actual.height }}
        <template v-if="rec.actual.fps"> · {{ rec.actual.fps }} fps</template>
        <template v-if="rec.segments > 1"> · {{ rec.segments }} segments assembled</template>
      </p>
      <p v-if="viewed && rec.result && viewed.take === rec.result.take" class="muted small num" data-testid="recording-viewed">
        {{ viewed.label }} · {{ duration(viewed.durationMs) }}
        <template v-if="viewed.width && viewed.height"> · {{ viewed.width }} × {{ viewed.height }}</template>
      </p>
      <div v-if="shownMarks.length" class="row" aria-label="Recording bookmarks">
        <button v-for="(bm, i) in shownMarks" :key="i" type="button" class="btn" @click="seekBookmark(bm)">
          Jump to mark {{ i + 1 }} ({{ duration(bm) }})
        </button>
      </div>
      <div class="row">
        <span class="pill" :class="recordingSaved ? 'saved' : 'unsaved'">
          {{ recordingSaved ? 'Saved' : 'Unsaved' }}
        </span>
        <button
          type="button"
          class="btn"
          data-testid="save-recording"
          :disabled="savingTakes.has(rec.result.take)"
          @click="saveTake(rec.result.take)"
        >
          Save recording…
        </button>
        <button type="button" class="btn" @click="copyTake(rec.result.take, true)">Copy file</button>
        <button v-if="unplayable" type="button" class="btn" @click="handOn('repair-media')">Repair</button>
        <template v-else>
          <button type="button" class="btn" @click="handOn('convert-video')">Convert or trim</button>
          <button type="button" class="btn" @click="handOn('convert-video', { format: 'gif' })">Make a GIF</button>
        </template>
        <button type="button" class="btn quiet" data-testid="discard-recording" @click="discardRecording">Discard</button>
      </div>
    </template>

    <div v-else-if="rec.phase === 'idle'" class="stage-card empty-stage">
      <h3>Ready to record</h3>
      <p class="muted">
        Choose a window or display to record. Audio stays off until you turn it on. Elapsed time starts only when real video
        arrives.
      </p>
    </div>
  </div>
</template>

<style scoped>
.pill {
  display: inline-block;
  padding: 2px 7px;
  border-radius: 999px;
  font-size: 11px;
  font-weight: 600;
  text-transform: capitalize;
  background: var(--sunken);
  color: var(--ink);
}
.pill.saved {
  background: var(--tint);
  color: var(--tint-ink);
}
.pill.unsaved,
.pill.recoverable {
  background: var(--warn-tint);
  color: var(--warn);
}
.pill.incomplete {
  background: var(--danger-tint);
  color: var(--danger);
}
.stage-card {
  display: flex;
  flex-direction: column;
  gap: 12px;
  padding: 20px;
  background: var(--panel);
  border: 1px solid var(--line);
  border-radius: var(--r);
}
.empty-stage {
  max-width: 560px;
}
.stage-card h3 {
  margin: 0;
  font-size: 16px;
}
.status-bar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 10px 12px;
  background: var(--panel);
  border: 1px solid var(--line);
  border-radius: var(--r);
}
.small {
  font-size: 12px;
}
.fill,
.board {
  flex: 1;
  min-height: 0;
}
.chooser {
  position: relative;
  width: fit-content;
  max-width: 100%;
}
.chooser video,
.film {
  display: block;
  max-width: 100%;
  max-height: 60vh;
  border-radius: var(--r-s);
  background: #000;
}
.dot {
  width: 10px;
  height: 10px;
  border-radius: 50%;
  display: inline-block;
}
.dot.recording {
  background: var(--danger);
}
.dot.paused {
  background: var(--warn);
}
</style>
