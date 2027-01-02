<script setup lang="ts">
/** Only the visible clip gets a decoder. Media stays behind the broker's handle-based range protocol. */
import { computed, nextTick, onUnmounted, ref, useTemplateRef, watch, type VNode } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { OutputFile } from '@/bindings/OutputFile';
import type { Operation } from '@/bindings/Operation';
import type { Values } from '@/lib/tools';
import { asError, call } from '@/lib/bridge';
import { brief, mediaUrl, type Shown } from '@/lib/clip';
import { bytes, explain } from '@/lib/format';
import { readParts, readTime, readTimes, writeParts, writeTime } from '@/lib/media';
import { boundary, merged, millis, type Interval } from '@/lib/clipTimeline';
import { useClipOverview } from '@/lib/useClipOverview';
import ClipTimeline from './ClipTimeline.vue';
import AudioCompare from './AudioCompare.vue';
import VideoGuide from './VideoGuide.vue';
import ReviewPauses from './ReviewPauses.vue';
import { useVisible } from '@/lib/shortcuts';
import AppIcon from './AppIcon.vue';

const props = defineProps<{
  file: OpenedFile;
  output?: OutputFile;
  video: boolean;
  locked: boolean;
  batch: boolean;
  /** The settings hold a range, and parts to remove. */
  range: boolean;
  cuts: boolean;
  /** The request as it stands, when a short sample of it makes sense. */
  request: { step: Operation; extras: OpenedFile[] } | null;
}>();
const emit = defineEmits<{ separate: [times: string] }>();
const settings = defineModel<Values>({ required: true });
const on = useVisible();
const source = useTemplateRef<HTMLMediaElement>('source');
const comparison = useTemplateRef<InstanceType<typeof AudioCompare>>('comparison');
const previewAt = ref(0);
function pauseSource() {
  if (source.value && !source.value.paused) source.value.pause();
}
const details = computed(() => (props.file.info?.type === 'media' ? props.file.info.details : null));
const video = computed(() => (details.value ? !!details.value.videoTracks : props.video));
/** A light copy stands in for a file the player refuses. It begins at `from` and may cover only a stretch. */
const light = ref<(Shown & { from: number }) | null>(null);
const src = computed(() => light.value?.url ?? mediaUrl(props.file.handle));
const offset = computed(() => light.value?.from ?? 0);
const result = ref('');
/** A player that has left the page goes on loading until it is told to stop. */
function unload({ el }: VNode) {
  const player = el as HTMLMediaElement;
  player.removeAttribute('src');
  player.load();
}
watch(
  () => [props.output?.handle, props.output?.saved],
  async (_, __, cleanup) => {
    result.value = '';
    if (!props.output) return;
    let live = true;
    let h = '';
    // The player goes first. One that is still loading would ask for a file that is gone.
    const release = () => {
      if (h) void nextTick(() => call('forget', { handles: [h] })).catch(() => undefined);
    };
    cleanup(() => {
      live = false;
      release();
    });
    try {
      h = (await call('useOutput', { handle: props.output.handle })).handle;
      if (live) result.value = mediaUrl(h);
      else release();
    } catch {
      if (live) result.value = '';
    }
  },
  { immediate: true },
);
const gif = computed(() => /\.gif$/i.test(props.file.name));
const original = computed(() => settings.value.preset === 'original');
const failed = ref(false),
  outputFailed = ref(false),
  playingClip = ref(false);
watch(result, () => {
  outputFailed.value = false;
});
const measured = ref(0);
const duration = computed(() => details.value?.duration || measured.value);
const start = computed(() => (original.value ? 0 : Number(settings.value.start ?? 0)));
const canEdit = computed(() => props.range && !props.locked && !original.value && duration.value > 0.001);
const marks = computed(() => {
  const values = readTimes(String(settings.value.markers ?? '')) ?? [];
  return [...new Set(values.filter((t) => t > 0 && t < duration.value))].sort((a, b) => a - b).slice(0, 200);
});
function setMarks(points: number[]) {
  settings.value = { ...settings.value, markers: points.map(boundary).join(' ') };
}
const canSilence = computed(
  () =>
    props.cuts &&
    'silences' in settings.value &&
    !original.value &&
    !settings.value.mute &&
    settings.value.format !== 'gif' &&
    !!details.value?.audioTracks,
);
const silences = computed(() => (canSilence.value ? (readParts(String(settings.value.silences ?? '')) ?? []) : []));
const removed = computed(() => (props.cuts && !original.value ? (readParts(String(settings.value.cuts ?? '')) ?? []) : []));
const end = computed(() =>
  original.value || !settings.value.duration
    ? duration.value
    : Math.min(duration.value, start.value + Number(settings.value.duration)),
);
const skipped = computed(() => merged(removed.value));
/** How much of the source is kept from a moment on. */
function keptFrom(begin: number): number {
  let left = end.value - begin;
  let at = begin;
  for (const [a, b] of skipped.value) {
    const [from, to] = [Math.max(a, at), Math.min(b, end.value)];
    if (to > from) left -= to - from;
    at = Math.max(at, b);
  }
  return Math.max(0, left);
}
const seconds = computed(() => keptFrom(start.value));
const estimate = computed(() => {
  const v = settings.value;
  if (!seconds.value || v.format === 'gif') return '';
  if (!props.range) return '';
  if (original.value) return v.mute ? '' : 'About ' + bytes(props.file.bytes);
  const step = props.request?.step;
  const limit = step?.op === 'media' ? step.settings.maxBytes : undefined;
  if (typeof limit === 'number' && limit > 0) return 'Target ' + bytes(limit);
  if (!props.video && ['flac', 'wav', 'aiff'].includes(String(v.format))) return '';
  if (props.video && !v.bitrateKbps) return 'Size depends on motion and detail';
  const tracks = props.video ? (v.mute ? 0 : (details.value?.audioTracks ?? 0)) : 1;
  const rates: Record<string, number> = { high: 192, small: 96, maximum: 64, email: 64, messaging: 80 };
  const audio = Number(v.audioKbps ?? rates[String(v.preset)] ?? 128) * tracks;
  return 'About ' + bytes(Math.round(((Number(v.bitrateKbps ?? 0) + audio) * 125 * seconds.value) / Number(v.speed ?? 1)));
});
const time = ref(0);
const playing = ref(false);
const loop = ref(false);
const ratio = ref(0);
function seek(target: number) {
  time.value = target;
  const player = source.value;
  if (!player?.readyState) return;
  if (light.value && (target < offset.value || target > offset.value + player.duration)) {
    void lighten(target);
    return;
  }
  player.currentTime = Math.max(0, Math.min(target - offset.value, player.duration || duration.value));
}
function setRange(a: number, b: number) {
  if (!canEdit.value || b <= a || millis(b - a) <= 0) return false;
  settings.value = { ...settings.value, start: a || null, duration: b >= duration.value ? null : millis(b - a) };
  source.value?.pause();
  return true;
}
function trim(side: 'start' | 'end', value: number) {
  if (setRange(side === 'start' ? value : start.value, side === 'end' ? value : end.value)) seek(value);
}
/** Typing a time is the exact way; what makes no sense is put back. */
function typed(side: 'start' | 'end', event: Event) {
  const field = event.target as HTMLInputElement;
  const value = readTime(field.value);
  if (value !== null && value <= duration.value) trim(side, value);
  field.value = boundary(
    value !== null && value <= duration.value && (side === 'start' ? value < end.value : value > start.value)
      ? value
      : side === 'start'
        ? start.value
        : end.value,
  );
}
function select(a: number, b: number) {
  if (setRange(a, b)) seek(a);
}
function markRange(key: 'cuts' | 'silences') {
  const part: Interval = [start.value, end.value];
  const parts = [...(key === 'cuts' ? removed.value : silences.value), part].sort((a, b) => a[0] - b[0]);
  settings.value = { ...settings.value, [key]: writeParts(parts), start: null, duration: null };
}
function keep(key: 'cuts' | 'silences', i: number) {
  const parts = key === 'cuts' ? removed.value : silences.value;
  settings.value = { ...settings.value, [key]: writeParts(parts.filter((_, n) => n !== i)) };
}
function nextKept(at: number) {
  return skipped.value.find(([a, b]) => at >= a && at < b)?.[1] ?? at;
}
async function playClip() {
  const player = source.value;
  if (!player) return;
  if (playingClip.value) {
    player.pause();
    return;
  }
  if (!seconds.value) return;
  seek(nextKept(start.value));
  playingClip.value = true;
  try {
    await player.play();
  } catch {
    playingClip.value = false;
  }
}
/** Native controls play the original. Play selection also skips cuts. The encoded sample includes effects. */
function checkEnd() {
  const player = source.value;
  if (!player) return;
  const now = player.currentTime + offset.value;
  time.value = now;
  if (!playingClip.value || player.seeking) return;
  const next = nextKept(now);
  if (next >= end.value) {
    if (loop.value && seconds.value) seek(nextKept(start.value));
    else player.pause();
  } else if (next !== now) seek(next);
}

let frame = 0;
function follow() {
  comparison.value?.pause();
  cancelAnimationFrame(frame);
  playing.value = true;
  let previous = 0;
  function tick(stamp: number) {
    if (!playing.value) return;
    if (stamp - previous >= 30) {
      previous = stamp;
      checkEnd();
    }
    frame = requestAnimationFrame(tick);
  }
  frame = requestAnimationFrame(tick);
}
function paused() {
  playing.value = false;
  cancelAnimationFrame(frame);
  const again = playingClip.value && loop.value && source.value?.ended && on.value;
  playingClip.value = false;
  if (again) void playClip();
}
watch(on, (visible) => {
  if (!visible) paused();
});
function readDuration() {
  const player = source.value;
  // Some players run the sound of a picture they can't show.
  if (player instanceof HTMLVideoElement && details.value?.videoTracks && !player.videoWidth) failed.value = true;
  if (player instanceof HTMLVideoElement && player.videoHeight) ratio.value = player.videoWidth / player.videoHeight;
  const t = player?.duration;
  if (t && Number.isFinite(t) && !light.value) measured.value = t;
  if (player && t && Number.isFinite(t)) {
    const position = time.value - offset.value;
    if (position > 0 && position < t) player.currentTime = position;
    else time.value = offset.value;
  }
}

/** Work that is only looked at: a light copy for the player, and a sample of the result. */
const busy = ref<'' | 'light' | 'sample'>(''),
  problem = ref('');
let job = '',
  generation = 0;
/** Take it out of the page first: the release waits only for a change that is already on its way. */
const release = (s: Shown | null) => s?.release();
async function look(kind: 'light' | 'sample', step: Operation, extras: OpenedFile[] = []): Promise<Shown | null> {
  const mine = ++generation;
  busy.value = kind;
  problem.value = '';
  try {
    const made = await brief(props.file, step, extras, (id) => {
      if (mine === generation) job = id;
      else cancel(id);
    });
    if (mine === generation) return made;
    release(made);
    return null;
  } catch (e) {
    const info = asError(e);
    if (mine === generation && info.code !== 'cancelled') problem.value = explain(info).title;
    return null;
  } finally {
    if (mine === generation) {
      busy.value = '';
      job = '';
    }
  }
}
const cancel = (job: string) => void call('cancel', { job }).catch(() => undefined);
const stop = () => {
  generation++;
  if (job) cancel(job);
  job = '';
  busy.value = '';
};
async function lighten(from: number) {
  if (busy.value) return;
  const begin = Math.max(0, Math.min(from, duration.value - 1));
  const made = await look('light', { op: 'media', format: 'webm', settings: { task: 'proxy', start: begin } });
  if (!made) return;
  const old = light.value;
  time.value = Math.max(begin, from);
  light.value = { ...made, from: begin };
  release(old);
  failed.value = false;
}
const sample = ref<Shown | null>(null);
const sampleFailed = ref(false);
const pace = computed(() => Number(settings.value.speed ?? 1));
/** Rough, because one stretch of a film differs from another. */
const guess = ref('');
async function trySample() {
  const r = props.request;
  if (busy.value || !seconds.value || r?.step.op !== 'media') return;
  const now = (source.value?.currentTime ?? 0) + offset.value;
  const at = now > start.value && keptFrom(now) >= 5 * pace.value ? now : start.value;
  const length = Math.min(5, keptFrom(at) / pace.value);
  const step = { ...r.step, settings: { ...r.step.settings, preview: 5, previewAt: at } };
  invalidateSample();
  const mine = sampleVersion;
  const made = await look('sample', step, r.extras);
  if (!made) return;
  if (mine !== sampleVersion) return release(made);
  sampleFailed.value = false;
  previewAt.value = at;
  sample.value = made;
  guess.value = `About ${bytes(Math.round((made.bytes / length) * (seconds.value / pace.value)))}`;
}
let sampleVersion = 0;
function invalidateSample() {
  sampleVersion++;
  if (busy.value === 'sample') stop();
  const old = sample.value;
  sample.value = null;
  release(old);
}
const identity = (f: OpenedFile) => [f.handle, f.revision];
watch(() => JSON.stringify([identity(props.file), props.request?.step, props.request?.extras.map(identity)]), invalidateSample);
onUnmounted(() => {
  cancelAnimationFrame(frame);
  stop();
  release(light.value);
  invalidateSample();
});

const { film, wave, region } = useClipOverview(() => props.file, on, playing, video, gif);
</script>

<template>
  <section class="preview" v-if="on" aria-label="Media preview">
    <div class="players">
      <figure>
        <figcaption class="num"><strong>Original</strong> {{ bytes(file.bytes) }}</figcaption>
        <div v-if="failed" class="stack">
          <p class="muted">
            {{
              details?.readable === false
                ? `This player can’t show ${details.codec.toUpperCase()} video, and it can only be copied here.`
                : 'This player can’t show the file as it is. It can still be processed.'
            }}
          </p>
          <button
            v-if="!light && details?.readable !== false"
            type="button"
            class="btn"
            :disabled="!!busy"
            @click="lighten(start)"
          >
            {{ busy === 'light' ? 'Preparing…' : 'Prepare a preview' }}
          </button>
        </div>
        <img v-else-if="gif" :src="src" alt="Original animation" @error="failed = true" />
        <div v-else :class="{ screen: video }">
          <div :class="{ frame: video && ratio }" :style="video && ratio ? { '--ratio': String(ratio) } : undefined">
            <component
              :is="video ? 'video' : 'audio'"
              ref="source"
              :src="src"
              controls
              playsinline
              preload="metadata"
              aria-label="Original media"
              @vue:before-unmount="unload"
              @error="failed = true"
              @loadedmetadata="readDuration"
              @timeupdate="checkEnd"
              @play="follow"
              @pause="paused"
              @emptied="paused"
            />
            <VideoGuide
              v-if="
                video &&
                ratio &&
                !locked &&
                !original &&
                settings.crop &&
                settings.crop !== 'none' &&
                (settings.fit ?? 'crop') === 'crop'
              "
              v-model="settings"
            />
          </div>
        </div>
      </figure>
      <figure v-if="!output && sample">
        <figcaption class="num"><strong>Estimated full file from sample</strong> {{ guess }}</figcaption>
        <p v-if="sampleFailed" class="muted">This player can’t show the sample. The size is an estimate from it.</p>
        <img v-else-if="settings.format === 'gif'" :src="sample.url" alt="Sample animation" />
        <AudioCompare
          v-else-if="!props.video && sample.handle && request?.step.op === 'media'"
          :key="sample.handle"
          ref="comparison"
          :sample="sample"
          :file="file"
          :at="previewAt"
          :settings="request.step.settings"
          @play="pauseSource"
          @failed="sampleFailed = true"
        />
        <component
          v-else
          :is="props.video ? 'video' : 'audio'"
          :src="sample.url"
          controls
          playsinline
          preload="metadata"
          aria-label="Sample of the result"
          @vue:before-unmount="unload"
          @error="sampleFailed = true"
        />
      </figure>
      <figure v-if="output && result">
        <figcaption class="num"><strong>Result</strong> {{ bytes(output.facts.bytes) }}</figcaption>
        <p v-if="outputFailed" class="muted">Open the result in a compatible player to review it.</p>
        <img v-else-if="/\.gif$/i.test(output.name)" :src="result" alt="Converted animation" @error="outputFailed = true" />
        <component
          v-else
          :is="props.video ? 'video' : 'audio'"
          :src="result"
          controls
          playsinline
          preload="metadata"
          aria-label="Converted media"
          @vue:before-unmount="unload"
          @error="outputFailed = true"
        />
      </figure>
    </div>
    <p v-if="light" class="hint">
      A light copy is shown{{ offset ? `, from ${writeTime(offset)}` : '' }}. The original is used for the result.
    </p>
    <p v-if="problem" class="note warn" role="status"><AppIcon name="warning" :size="18" />{{ problem }}</p>
    <div class="row num" v-if="duration">
      <strong>{{ writeTime(seconds) }}</strong>
      <span v-if="!output" class="muted grow">{{ estimate }}</span>
      <button v-if="!gif && !failed && seconds" type="button" class="link" @click="playClip">
        {{ playingClip ? 'Pause' : 'Play selection' }}
      </button>
      <button
        v-if="!gif && !failed && seconds && range"
        type="button"
        class="link loop"
        :aria-pressed="loop"
        @click="loop = !loop"
      >
        Loop
      </button>
      <button v-if="busy" type="button" class="link" @click="stop">Cancel</button>
      <button v-if="!output && !locked && request" type="button" class="link" :disabled="!!busy" @click="trySample">
        {{ busy === 'sample' ? 'Making a sample…' : 'Try 5 seconds' }}
      </button>
    </div>
    <ClipTimeline
      v-if="!gif && duration > 0.001"
      :duration="duration"
      :time="time"
      :start="start"
      :end="end"
      :removed="removed"
      :markers="marks"
      :markable="canEdit && cuts"
      @markers="setMarks"
      @separate="emit('separate', marks.map(boundary).join(' '))"
      :silences="silences"
      :video="video"
      :fps="details?.variable ? undefined : details?.fps"
      :wave="wave"
      :film="film"
      :editable="canEdit"
      :playable="!failed"
      :playing="playing"
      @view="region = $event"
      @seek="seek"
      @select="select"
      @play="playClip"
    />
    <template v-if="canEdit">
      <div class="bounds">
        <div
          v-for="side in ['start', 'end'] as const"
          :key="side"
          class="mark num"
          :data-media-field="side === 'start' ? 'start' : 'duration'"
        >
          <span aria-hidden="true">{{ side === 'start' ? 'Start' : 'End' }}</span>
          <input
            type="range"
            :aria-label="side === 'start' ? 'Start' : 'End'"
            :min="side === 'start' ? 0 : start + 0.001"
            :max="side === 'start' ? Math.max(0, end - 0.001) : duration"
            step="0.001"
            :value="side === 'start' ? start : end"
            :aria-valuetext="boundary(side === 'start' ? start : end)"
            @input="trim(side, ($event.target as HTMLInputElement).valueAsNumber)"
          />
          <input
            class="input time"
            :aria-label="side === 'start' ? 'Start time' : 'End time'"
            :value="boundary(side === 'start' ? start : end)"
            @change="typed(side, $event)"
          />
        </div>
      </div>
      <ul v-if="removed.length" class="parts" aria-label="Removed parts">
        <li v-for="(p, i) in removed" :key="i" class="num">
          {{ boundary(p[0]) }} – {{ boundary(p[1])
          }}<button
            type="button"
            class="icon-btn"
            :aria-label="`Keep ${boundary(p[0])} to ${boundary(p[1])}`"
            @click="keep('cuts', i)"
          >
            <AppIcon name="close" :size="14" />
          </button>
        </li>
      </ul>
      <ul v-if="silences.length" class="parts" aria-label="Silenced parts">
        <li v-for="(p, i) in silences" :key="i" class="num">
          Silent {{ boundary(p[0]) }} – {{ boundary(p[1]) }}
          <button
            type="button"
            class="icon-btn"
            :aria-label="`Restore sound from ${boundary(p[0])} to ${boundary(p[1])}`"
            @click="keep('silences', i)"
          >
            <AppIcon name="close" :size="14" />
          </button>
        </li>
      </ul>
      <div class="row">
        <button
          v-if="cuts"
          data-media-field="cuts"
          type="button"
          class="link"
          :disabled="start === 0 && end === duration"
          @click="markRange('cuts')"
        >
          Remove this range
        </button>
        <button
          v-if="canSilence"
          data-media-field="silences"
          type="button"
          class="link"
          :disabled="start === 0 && end === duration"
          title="Mute this range in the result and keep its length"
          @click="markRange('silences')"
        >
          Silence range
        </button>
        <span class="grow"></span>
        <button type="button" class="link" @click="settings = { ...settings, start: null, duration: null }">Reset range</button>
      </div>
      <p v-if="batch" class="hint">These times apply to every file.</p>
      <p v-if="canSilence && request" class="hint">
        Play selection skips cuts in the original. Try 5 seconds to hear edits. Fade out applies to the full export.
      </p>
      <ReviewPauses
        v-if="canSilence && wave.length && !props.video"
        :wave="wave"
        :duration="duration"
        :removed="removed"
        @select="select"
      />
    </template>
  </section>
</template>

<style scoped>
.preview {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: 10px;
  padding: 12px;
  background: var(--panel);
  border: 1px solid var(--line);
  border-radius: var(--r-l);
}
.preview > .row {
  flex-wrap: wrap;
}
.players {
  display: flex;
  gap: 12px;
  align-items: center;
}
figure {
  margin: 0;
  min-width: 0;
  flex: 1;
}
figcaption {
  display: flex;
  justify-content: space-between;
  margin-bottom: 8px;
}
video,
audio,
img {
  display: block;
  width: 100%;
  border-radius: 8px;
}
video,
img {
  height: clamp(140px, 28vh, 360px);
  object-fit: contain;
  background: #101613;
}
.screen {
  --frame-height: clamp(148px, calc(100vh - 535px), 540px);
  display: grid;
  justify-items: center;
  align-items: center;
  background: #101613;
  border-radius: 8px;
  min-height: var(--frame-height);
}
.frame {
  position: relative;
  width: min(100%, calc(var(--frame-height) * var(--ratio)));
  aspect-ratio: var(--ratio);
}
.frame video {
  height: 100%;
}
.loop {
  padding: 3px 8px;
  border-radius: var(--r-s);
}
.loop[aria-pressed='true'] {
  background: var(--action);
  color: var(--on-action);
}
.bounds {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(100%, 245px), 1fr));
  gap: 8px 18px;
}
.parts {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}
.parts li {
  display: flex;
  align-items: center;
  gap: 2px;
  padding-left: 10px;
  font-size: 12.5px;
  background: var(--sunken);
  border-radius: 99px;
}
.mark {
  display: grid;
  grid-template-columns: 36px minmax(0, 1fr) 110px;
  align-items: center;
  gap: 10px;
}
input[type='range'] {
  width: 100%;
  cursor: pointer;
  accent-color: var(--action);
}
.time {
  min-height: 28px;
  padding: 2px 8px;
  text-align: right;
}
</style>
