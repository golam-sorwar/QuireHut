<script setup lang="ts">
import { computed, ref, useTemplateRef, watch } from 'vue';
import { boundary, clamp, columns, millis, peakIndex, timeAt, viewport, type Interval } from '@/lib/clipTimeline';
import AppIcon from './AppIcon.vue';

const props = defineProps<{
  duration: number;
  time: number;
  start: number;
  end: number;
  removed: Interval[];
  markers: number[];
  markable: boolean;
  silences: Interval[];
  film: string[];
  wave: number[];
  video: boolean;
  fps?: number;
  playing: boolean;
  editable: boolean;
  playable: boolean;
}>();
const emit = defineEmits<{
  seek: [time: number];
  select: [a: number, b: number];
  view: [region: Interval];
  play: [];
  markers: [times: number[]];
  separate: [];
}>();
const snap = ref(true);
const here = computed(() => millis(props.time));
const canSplit = computed(
  () => here.value > 0 && here.value < props.duration && !props.markers.includes(here.value) && props.markers.length < 200,
);
function split() {
  if (props.markable && canSplit.value)
    emit(
      'markers',
      [...props.markers, here.value].sort((a, b) => a - b),
    );
}
const edges = computed(() => [0, ...props.markers, props.duration]);
function choose(index: number) {
  const a = edges.value[index],
    b = edges.value[index + 1];
  if (a !== undefined && b !== undefined) emit('select', a, b);
}
const window = ref<Interval | null>(null);
const view = computed<Interval>(() => window.value ?? [0, props.duration]);
const width = computed(() => view.value[1] - view.value[0]);
const zoom = computed(() => props.duration / width.value);
const draft = ref<Interval | null>(null);
const selection = computed<Interval>(() => draft.value ?? [props.start, props.end]);
const ticks = computed(() => Array.from({ length: 5 }, (_, i) => view.value[0] + (width.value * i) / 4));
const step = computed(() => (props.video ? (props.fps ? 1 / props.fps : 0.1) : 0.01));
const stepLabel = computed(() => (props.video && props.fps ? 'one frame interval' : props.video ? '100 ms' : '10 ms'));
const percent = (t: number) => (100 * (t - view.value[0])) / width.value + '%';
const place = ([a, b]: Interval) => ({
  left: percent(Math.max(view.value[0], a)),
  width: (100 * Math.max(0, Math.min(b, view.value[1]) - Math.max(a, view.value[0]))) / width.value + '%',
});
const inside = (t: number) => t >= view.value[0] && t <= view.value[1];
function show(t: number, span = width.value) {
  window.value = span >= props.duration ? null : viewport(props.duration, t, span);
}
function zoomBy(factor: number) {
  const center = inside(props.time) ? props.time : (view.value[0] + view.value[1]) / 2;
  show(center, width.value * factor);
}
function seek(to: number) {
  if (!props.playable && !props.editable) return;
  const t = clamp(to, 0, props.duration);
  if (!inside(t)) show(t);
  emit('seek', t);
}
watch(window, (v) => emit('view', v ?? [0, 0]), { immediate: true });
watch(
  () => props.duration,
  () => {
    window.value = null;
  },
);
watch(
  () => props.time,
  (t) => {
    if (props.playing && !inside(t)) show(t + width.value * 0.45);
  },
);
function key(e: KeyboardEvent) {
  if (e.altKey || e.ctrlKey || e.metaKey) return;
  const change = e.shiftKey ? 0.001 : step.value;
  switch (e.key) {
    case 'ArrowLeft':
      seek(props.time - change);
      break;
    case 'ArrowRight':
      seek(props.time + change);
      break;
    case 'Home':
      seek(0);
      break;
    case 'End':
      seek(props.duration);
      break;
    case 's':
    case 'S':
      split();
      break;
    case '+':
    case '=':
      zoomBy(0.5);
      break;
    case '-':
      zoomBy(2);
      break;
    case '0':
      window.value = null;
      break;
    case ' ':
      if (props.playable) emit('play');
      break;
    default:
      return;
  }
  e.preventDefault();
  e.stopPropagation();
}

const track = useTemplateRef<HTMLDivElement>('track');
let anchor = 0;
let origin = 0;
let pointer: number | null = null;
const at = (e: PointerEvent) => {
  const box = track.value!.getBoundingClientRect();
  const t = timeAt(e.clientX - box.left, box.width, view.value);
  if (!snap.value || !props.editable || e.altKey || !box.width) return t;
  const radius = (6 * width.value) / box.width;
  let nearest = t;
  let distance = radius;
  for (const point of [...edges.value, props.time, props.start, props.end, ...props.removed.flat(), ...props.silences.flat()]) {
    const d = Math.abs(t - point);
    if (inside(point) && d < distance) {
      nearest = point;
      distance = d;
    }
  }
  return nearest;
};
function down(e: PointerEvent) {
  if (e.button !== 0 || pointer !== null) return;
  const target = e.target as HTMLElement;
  anchor = target.classList.contains('leading') ? props.end : target.classList.contains('trailing') ? props.start : at(e);
  pointer = e.pointerId;
  origin = e.clientX;
  track.value!.focus({ preventScroll: true });
  track.value!.setPointerCapture(e.pointerId);
}
function move(e: PointerEvent) {
  if (pointer !== e.pointerId || !props.editable || (!draft.value && Math.abs(e.clientX - origin) < 3)) return;
  const t = at(e);
  draft.value = [millis(Math.min(t, anchor)), millis(Math.max(t, anchor))];
}
function cancel() {
  draft.value = null;
  pointer = null;
}
function up(e: PointerEvent) {
  if (pointer !== e.pointerId) return;
  move(e);
  if (draft.value && props.editable && draft.value[1] > draft.value[0]) emit('select', ...draft.value);
  else seek(at(e));
  cancel();
}

// No canvas reads or redraws on a playback tick.
const index = computed(() => peakIndex(props.wave));
const overview = useTemplateRef<HTMLCanvasElement>('overview');
const detail = useTemplateRef<HTMLCanvasElement>('detail');
function paint(canvas: HTMLCanvasElement | null, region: Interval) {
  if (!canvas || !props.wave.length) return;
  const ctx = canvas.getContext('2d');
  if (!ctx) return;
  const { width, height } = canvas;
  ctx.clearRect(0, 0, width, height);
  ctx.fillStyle = getComputedStyle(canvas).color;
  const bars = columns(index.value, region, props.duration, width / 2);
  bars.forEach((v, i) => {
    const h = Math.max(1, (v / 100) * height);
    ctx.fillRect(i * 2, (height - h) / 2, 1.65, h);
  });
}
watch([overview, index, () => props.duration], () => paint(overview.value, [0, props.duration]), { flush: 'post' });
watch([detail, index, view], () => paint(detail.value, view.value), { flush: 'post' });
const peak = computed(
  () => props.wave[Math.min(props.wave.length - 1, Math.floor((props.time / props.duration) * props.wave.length))] ?? 0,
);
</script>

<template>
  <div class="timeline num" role="group" aria-label="Timeline">
    <div class="transport">
      <template v-if="playable">
        <button type="button" class="icon-btn" aria-label="Seek to beginning" title="Beginning" @click="seek(0)">|‹</button>
        <button
          type="button"
          class="icon-btn"
          :aria-label="'Back ' + stepLabel"
          :title="'Back ' + stepLabel"
          @click="seek(time - step)"
        >
          ‹
        </button>
        <strong>{{ boundary(time) }}</strong>
        <button
          type="button"
          class="icon-btn"
          :aria-label="'Forward ' + stepLabel"
          :title="'Forward ' + stepLabel"
          @click="seek(time + step)"
        >
          ›
        </button>
        <button type="button" class="icon-btn" aria-label="Seek to end" title="End" @click="seek(duration)">›|</button>
      </template>
      <template v-if="markable">
        <button
          type="button"
          class="btn quiet split-point"
          aria-label="Split at playhead"
          title="Split at playhead (S). Select a part to keep or remove."
          :disabled="!canSplit"
          @click="split"
        >
          <AppIcon name="split" :size="16" />Split
        </button>
        <button
          type="button"
          class="btn quiet split-point"
          :aria-pressed="snap"
          title="Align to nearby edits and the playhead. Hold Alt to move freely."
          @click="snap = !snap"
        >
          Snap
        </button>
      </template>
      <span class="grow"></span>
      <button
        type="button"
        v-if="editable && (start > 0 || end < duration)"
        class="link"
        @click="show((start + end) / 2, (end - start) * 1.15)"
      >
        Zoom to range
      </button>
      <button type="button" class="icon-btn" aria-label="Zoom out" :disabled="!window" @click="zoomBy(2)">
        <AppIcon name="minus" :size="16" />
      </button>
      <button
        type="button"
        class="fit"
        aria-label="Fit whole timeline"
        title="Fit whole timeline"
        :disabled="!window"
        @click="window = null"
      >
        {{ +zoom.toFixed(1) }}×
      </button>
      <button type="button" class="icon-btn" aria-label="Zoom in" :disabled="width <= 0.100001" @click="zoomBy(0.5)">
        <AppIcon name="plus" :size="16" />
      </button>
    </div>
    <div class="overview" v-if="(!video && wave.length) || window">
      <canvas v-if="wave.length" ref="overview" width="1000" height="44" aria-hidden="true" />
      <span :style="{ left: (100 * view[0]) / duration + '%', width: 100 / zoom + '%' }"></span>
      <input
        v-if="window"
        type="range"
        aria-label="Timeline position"
        :aria-valuetext="boundary(view[0])"
        min="0"
        :max="duration - width"
        step="any"
        :value="view[0]"
        @input="show(($event.target as HTMLInputElement).valueAsNumber + width / 2)"
      />
    </div>
    <div class="ruler" aria-hidden="true">
      <span v-for="tick in ticks" :key="tick">{{ boundary(tick) }}</span>
    </div>
    <div
      ref="track"
      class="track"
      :class="{ movie: video }"
      role="slider"
      :tabindex="playable || editable ? 0 : -1"
      aria-label="Playhead"
      :aria-valuenow="time"
      :aria-valuetext="boundary(time)"
      aria-valuemin="0"
      :aria-valuemax="duration"
      :aria-disabled="!playable && !editable"
      title="Click to seek. Drag to select. Use arrow keys to step, or Shift and an arrow key for 1 ms."
      @pointerdown="down"
      @pointermove="move"
      @pointerup="up"
      @pointercancel="cancel"
      @lostpointercapture="cancel"
      @keydown="key"
    >
      <div v-if="video" class="film">
        <img v-for="(p, i) in film" :key="i" :src="p || undefined" draggable="false" alt="" />
      </div>
      <canvas v-if="wave.length" ref="detail" class="loud" width="1600" height="200" aria-hidden="true" />
      <span v-for="(p, i) in removed" :key="'r' + i" class="gone" :style="place(p)"></span>
      <span v-for="(p, i) in silences" :key="'s' + i" class="silenced" :style="place(p)"></span>
      <template v-if="editable">
        <span class="selection" :style="place(selection)">
          <i v-if="inside(selection[0])" class="leading"></i>
          <i v-if="inside(selection[1])" class="trailing"></i>
        </span>
      </template>
      <template v-if="markable">
        <span v-for="marker in markers.filter(inside)" :key="marker" class="marker" :style="{ left: percent(marker) }"></span>
      </template>
      <span v-if="inside(time)" class="head" :style="{ left: percent(time) }"></span>
    </div>
    <div v-if="markable && markers.length" class="segments">
      <div class="parts" role="group" aria-label="Select a part">
        <template v-for="(edge, i) in edges.slice(0, -1)" :key="edge">
          <button
            v-if="i"
            type="button"
            class="icon-btn"
            :aria-label="'Remove split at ' + boundary(edge)"
            :title="'Remove split at ' + boundary(edge)"
            @click="
              emit(
                'markers',
                markers.filter((t) => t !== edge),
              )
            "
          >
            <AppIcon name="close" :size="14" />
          </button>
          <button
            type="button"
            class="btn quiet split-point"
            :aria-pressed="start === edge && end === edges[i + 1]"
            :title="boundary(edge) + ' – ' + boundary(edges[i + 1]!)"
            @click="choose(i)"
          >
            Part {{ i + 1 }}
          </button>
        </template>
      </div>
      <button
        type="button"
        class="link"
        title="Open Split in a new tab with the original file and these points. Other edits stay here."
        @click="emit('separate')"
      >
        Split original into files
      </button>
    </div>
    <div class="foot">
      <span class="hint grow">{{
        draft ? boundary(draft[0]) + ' – ' + boundary(draft[1]) : editable ? 'Drag to select · Click to seek' : 'Click to seek'
      }}</span>
      <template v-if="wave.length && !video">
        <span class="hint" title="Approximate peak in the first audio track, mixed to mono before effects.">Source peak</span>
        <meter aria-label="Approximate source peak" min="0" max="100" :value="peak" />
        <span class="hint">{{ peak }}%</span>
      </template>
    </div>
  </div>
</template>

<style scoped>
.timeline {
  min-width: 0;
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: 6px;
  container-type: inline-size;
}
.transport,
.foot,
.ruler {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 6px;
}
.transport {
  gap: 3px;
  font-size: 13px;
}
.segments,
.parts {
  display: flex;
  align-items: center;
  gap: 4px;
  min-width: 0;
}
.segments {
  flex-wrap: wrap;
}
.parts {
  overflow-x: auto;
  padding: 3px;
  flex: 1 1 190px;
}
.parts button {
  flex-shrink: 0;
}
.btn.split-point {
  min-height: 28px;
  font-size: var(--text-s);
  padding-inline: 8px;
}
.split-point[aria-pressed='true'] {
  color: var(--accent);
  background: var(--light);
}
.marker {
  position: absolute;
  inset-block: 0;
  width: 2px;
  background: white;
  box-shadow: 0 0 0 1px var(--accent);
}
.transport strong {
  text-align: center;
  min-width: 82px;
}
.transport button.icon-btn {
  height: 28px;
  width: 28px;
  font-size: 19px;
  font-weight: 500;
}
.fit {
  color: var(--action);
  background: transparent;
  min-width: 38px;
  min-height: 28px;
  font-size: 13px;
}
.ruler {
  justify-content: space-between;
  color: var(--muted);
  font-size: 11px;
}
@container (max-width: 380px) {
  .ruler span:nth-child(even) {
    display: none;
  }
}
.overview,
.track {
  position: relative;
  overflow: hidden;
  border-radius: var(--r-s);
  background: var(--sunken);
  user-select: none;
}
.overview {
  height: 24px;
}
.overview span {
  position: absolute;
  inset-block: 0;
  border-radius: 4px;
  border: 1px solid var(--action);
  box-shadow: 0 0 0 100vw #0004;
}
.overview canvas,
.overview input {
  position: absolute;
  inset: 0;
  height: 100%;
  width: 100%;
  margin: 0;
  color: #438dcd;
}
.overview input {
  opacity: 0;
  cursor: ew-resize;
}
.overview:focus-within {
  outline: 2px solid var(--focus);
}
.track {
  touch-action: none;
  cursor: crosshair;
  background: repeating-linear-gradient(to right, var(--line) 0 1px, transparent 1px 5%), var(--sunken);
  min-height: 54px;
}
.track > * {
  pointer-events: none;
}
.film {
  display: grid;
  grid-template-columns: repeat(12, minmax(0, 1fr));
  height: 44px;
}
.film img {
  width: 100%;
  height: 44px;
  object-fit: cover;
}
.loud {
  display: block;
  width: 100%;
  height: clamp(110px, 18vh, 185px);
  color: #3685c8;
}
.movie .loud {
  height: 42px;
}
.selection,
.gone,
.silenced,
.head {
  position: absolute;
  inset-block: 0;
}
.selection {
  border-block: 2px solid var(--action);
  border-radius: var(--r-s);
  box-shadow: 0 0 0 100vw #0007;
}
.selection i {
  position: absolute;
  pointer-events: auto;
  inset-block: 0;
  width: 10px;
  background: var(--action);
  display: grid;
  place-items: center;
  cursor: ew-resize;
}
.selection i::before {
  content: '';
  width: 2px;
  height: 14px;
  background: var(--on-action);
}
.leading {
  left: 0;
  border-radius: 4px 0 0 4px;
}
.trailing {
  right: 0;
  border-radius: 0 4px 4px 0;
}
.gone {
  background: repeating-linear-gradient(135deg, var(--danger) 0 3px, transparent 3px 8px);
  opacity: 0.75;
}
.silenced {
  background: var(--stage);
  border-inline: 1px dotted var(--muted);
}
.silenced::after {
  content: '';
  position: absolute;
  inset: 50% 0 auto;
  border-top: 1px solid var(--muted);
}
.head {
  width: 2px;
  background: #e85337;
  transform: translateX(-50%);
}
.head::before {
  content: '';
  position: absolute;
  left: -4px;
  top: 0;
  border: 5px solid transparent;
  border-top: 8px solid #e85337;
}
.foot meter {
  width: 80px;
  accent-color: var(--action);
}
</style>
