<script lang="ts">
import type { ExportOptions } from './export';
import type { TimeRange } from './timeline';
import type { KeySettings, PointerSettings, ZoomBlock } from './zooms';

/** Non-destructive edit plan saved beside a Studio recording or video. */
export interface StudioPlan {
  trimStartMs: number;
  trimEndMs: number;
  cuts: TimeRange[];
  speed: number;
  zoomsEnabled: boolean;
  zooms: ZoomBlock[];
  savedWhenDisabled: ZoomBlock[];
  pointer: PointerSettings;
  keys: KeySettings;
  exportOptions: ExportOptions;
}

export interface StudioExportPayload {
  plan: StudioPlan;
  options: ExportOptions;
}
</script>

<script setup lang="ts">
/** Studio editing workspace with preview canvas, timeline, undo/redo, auto-saved plan and side panel. */
import { computed, onBeforeUnmount, onMounted, ref, useId, watch } from 'vue';
import ExportPanel from './ExportPanel.vue';
import { DEFAULT_SMOOTHING, autoZooms, smoothPointerAt, viewportAt, type PointerSample } from './motion';
import { MAX_SPEED, MIN_SPEED, cutRange, handleTimelineKey, outputDurationMs, splitAt, type TimelineState } from './timeline';
import {
  ZOOM_MAX_SCALE,
  ZOOM_MIN_SCALE,
  addZoom,
  enforceNoOverlap,
  removeZoom,
  setZoomsEnabled,
  updateZoom,
  visibleTrackControls,
  type KeyPosition,
  type ZoomTrackState,
} from './zooms';

type SidePanelMode = 'zooms' | 'export';

const MAX_HISTORY = 100;
const DEFAULT_ZOOM_DURATION_MS = 1800;
const DEFAULT_ZOOM_SCALE = 2.0;
const DEFAULT_CUT_SPAN_MS = 1000;
const PREVIEW_MAX_WIDTH = 960;
const PREVIEW_MAX_HEIGHT = 540;
const SPEED_PRESETS = [0.5, 1, 1.5, 2] as const;
const KEY_POSITIONS: readonly { id: KeyPosition; label: string }[] = [
  { id: 'bottom', label: 'Bottom center' },
  { id: 'top', label: 'Top center' },
  { id: 'bottom-left', label: 'Bottom left' },
  { id: 'bottom-right', label: 'Bottom right' },
];

const props = withDefaults(
  defineProps<{
    title?: string;
    durationMs: number;
    width: number;
    height: number;
    samples?: PointerSample[];
    hasPointerTrack?: boolean;
    hasKeyTrack?: boolean;
    initialPlan?: Partial<StudioPlan>;
    savePlan?: (plan: StudioPlan) => void | Promise<void>;
  }>(),
  {
    title: 'Untitled recording',
    samples: () => [],
    hasPointerTrack: undefined,
    hasKeyTrack: false,
    initialPlan: undefined,
    savePlan: undefined,
  },
);

const emit = defineEmits<{
  'save-plan': [plan: StudioPlan];
  export: [payload: StudioExportPayload];
  close: [];
}>();

const titleId = useId();
const speedId = useId();
const trimStartId = useId();
const trimEndId = useId();
const pointerSizeId = useId();
const pointerSmoothId = useId();
const keyPosId = useId();
const keySizeId = useId();

const safeDuration = computed(() => (Number.isFinite(props.durationMs) && props.durationMs > 0 ? props.durationMs : 0));

function clamp(value: number, min: number, max: number): number {
  if (!Number.isFinite(value)) return min;
  if (value < min) return min;
  if (value > max) return max;
  return value;
}

function cloneZoomBlock(block: ZoomBlock): ZoomBlock {
  const copy: ZoomBlock = {
    id: block.id,
    startMs: block.startMs,
    endMs: block.endMs,
    cx: block.cx,
    cy: block.cy,
    scale: block.scale,
  };
  if (block.auto !== undefined) {
    copy.auto = block.auto;
  }
  return copy;
}

function cloneCuts(cuts: readonly TimeRange[]): TimeRange[] {
  return cuts.map((cut) => ({ startMs: cut.startMs, endMs: cut.endMs }));
}

function clonePlan(plan: StudioPlan): StudioPlan {
  return {
    trimStartMs: plan.trimStartMs,
    trimEndMs: plan.trimEndMs,
    cuts: cloneCuts(plan.cuts),
    speed: plan.speed,
    zoomsEnabled: plan.zoomsEnabled,
    zooms: plan.zooms.map(cloneZoomBlock),
    savedWhenDisabled: plan.savedWhenDisabled.map(cloneZoomBlock),
    pointer: { ...plan.pointer },
    keys: { ...plan.keys },
    exportOptions: { ...plan.exportOptions },
  };
}

function normalisePlan(raw: Partial<StudioPlan> | undefined, durationMs: number): StudioPlan {
  const dur = Number.isFinite(durationMs) && durationMs > 0 ? durationMs : 0;
  const trimStartMs = clamp(raw?.trimStartMs ?? 0, 0, dur);
  const trimEndMs = clamp(raw?.trimEndMs ?? dur, trimStartMs, dur);
  const speed = clamp(raw?.speed ?? 1, MIN_SPEED, MAX_SPEED);
  const cuts = Array.isArray(raw?.cuts)
    ? cloneCuts(
        raw.cuts.filter(
          (c) =>
            c &&
            Number.isFinite(c.startMs) &&
            Number.isFinite(c.endMs) &&
            c.startMs >= 0 &&
            c.endMs <= dur &&
            c.endMs >= c.startMs,
        ),
      )
    : [];
  const zoomsEnabled = raw?.zoomsEnabled ?? true;
  const rawZooms = Array.isArray(raw?.zooms) ? raw.zooms.map(cloneZoomBlock) : [];
  const rawSaved = Array.isArray(raw?.savedWhenDisabled) ? raw.savedWhenDisabled.map(cloneZoomBlock) : [];
  const pointer: PointerSettings = {
    size: clamp(raw?.pointer?.size ?? 1, 0.5, 2.5),
    smoothness: clamp(raw?.pointer?.smoothness ?? DEFAULT_SMOOTHING, 0, 1),
    clickEffect: raw?.pointer?.clickEffect ?? true,
    hideWhenResting: raw?.pointer?.hideWhenResting ?? false,
  };
  const keys: KeySettings = {
    show: raw?.keys?.show ?? false,
    position: raw?.keys?.position ?? 'bottom',
    size: clamp(raw?.keys?.size ?? 1, 0.6, 2),
  };
  const exportOptions: ExportOptions = {
    choice: raw?.exportOptions?.choice ?? 'copy',
    quality: raw?.exportOptions?.quality ?? 'balanced',
  };
  return {
    trimStartMs,
    trimEndMs,
    cuts,
    speed,
    zoomsEnabled,
    zooms: enforceNoOverlap(rawZooms, dur),
    savedWhenDisabled: enforceNoOverlap(rawSaved, dur),
    pointer,
    keys,
    exportOptions,
  };
}

const seed = normalisePlan(props.initialPlan, props.durationMs);

const trimStartMs = ref(seed.trimStartMs);
const trimEndMs = ref(seed.trimEndMs);
const cuts = ref<TimeRange[]>(cloneCuts(seed.cuts));
const speed = ref(seed.speed);
const zoomsEnabled = ref(seed.zoomsEnabled);
const zooms = ref<ZoomBlock[]>(seed.zooms.map(cloneZoomBlock));
const savedWhenDisabled = ref<ZoomBlock[]>(seed.savedWhenDisabled.map(cloneZoomBlock));
const pointer = ref<PointerSettings>({ ...seed.pointer });
const keys = ref<KeySettings>({ ...seed.keys });
const exportOptions = ref<ExportOptions>({ ...seed.exportOptions });

const playheadMs = ref(seed.trimStartMs);
const markInMs = ref<number | null>(null);
const markOutMs = ref<number | null>(null);
const playing = ref(false);
const shuttleRate = ref(1);
const sidePanel = ref<SidePanelMode>('zooms');
const selectedZoomId = ref<string | null>(null);
const previewCanvas = ref<HTMLCanvasElement | null>(null);
const timelineTrack = ref<HTMLElement | null>(null);

const past = ref<StudioPlan[]>([]);
const future = ref<StudioPlan[]>([]);

let zoomCounter = 1;
let rafId: number | null = null;
let lastFrameTs: number | null = null;
let scrubbing = false;
const handledKeys = new WeakSet<Event>();

const effectiveHasPointer = computed(() =>
  props.hasPointerTrack !== undefined ? props.hasPointerTrack : props.samples.length > 0,
);
const controls = computed(() =>
  visibleTrackControls({
    hasPointer: effectiveHasPointer.value,
    hasKeys: Boolean(props.hasKeyTrack),
  }),
);
const canAutoZoom = computed(() => effectiveHasPointer.value && props.samples.length > 0 && safeDuration.value > 0);
const canUndo = computed(() => past.value.length > 0);
const canRedo = computed(() => future.value.length > 0);
const zoomsPanelLabel = computed(() => (controls.value.showPointer || controls.value.showKeys ? 'Zooms & pointer' : 'Zooms'));

const timelineState = computed<TimelineState>(() => ({
  durationMs: safeDuration.value,
  trimStartMs: trimStartMs.value,
  trimEndMs: trimEndMs.value,
  cuts: cuts.value,
  speed: speed.value,
  bookmarks: [],
  playheadMs: playheadMs.value,
  markInMs: markInMs.value,
  markOutMs: markOutMs.value,
  zoom: 1,
}));

const outDurationMs = computed(() => outputDurationMs(timelineState.value));
const realCuts = computed(() => cuts.value.filter((c) => c.endMs > c.startMs));
const splitMarkers = computed(() => cuts.value.filter((c) => c.endMs === c.startMs));

const activeZoomWindows = computed(() =>
  zoomsEnabled.value
    ? zooms.value.map((z) => ({
        startMs: z.startMs,
        endMs: z.endMs,
        cx: z.cx,
        cy: z.cy,
        scale: z.scale,
      }))
    : [],
);

const currentViewport = computed(() => viewportAt(playheadMs.value, activeZoomWindows.value));

const isCutAtPlayhead = computed(() => {
  const t = playheadMs.value;
  if (t < trimStartMs.value || t > trimEndMs.value) return true;
  return realCuts.value.some((c) => t >= c.startMs && t < c.endMs);
});

const playheadPct = computed(() => percentOf(playheadMs.value));
const trimStartPct = computed(() => percentOf(trimStartMs.value));
const trimEndPct = computed(() => percentOf(trimEndMs.value));

function percentOf(ms: number): number {
  if (safeDuration.value <= 0) return 0;
  return clamp((ms / safeDuration.value) * 100, 0, 100);
}

function currentPlan(): StudioPlan {
  return {
    trimStartMs: trimStartMs.value,
    trimEndMs: trimEndMs.value,
    cuts: cloneCuts(cuts.value),
    speed: speed.value,
    zoomsEnabled: zoomsEnabled.value,
    zooms: zooms.value.map(cloneZoomBlock),
    savedWhenDisabled: savedWhenDisabled.value.map(cloneZoomBlock),
    pointer: { ...pointer.value },
    keys: { ...keys.value },
    exportOptions: { ...exportOptions.value },
  };
}

function applyPlan(plan: StudioPlan) {
  trimStartMs.value = plan.trimStartMs;
  trimEndMs.value = plan.trimEndMs;
  cuts.value = cloneCuts(plan.cuts);
  speed.value = plan.speed;
  zoomsEnabled.value = plan.zoomsEnabled;
  zooms.value = plan.zooms.map(cloneZoomBlock);
  savedWhenDisabled.value = plan.savedWhenDisabled.map(cloneZoomBlock);
  pointer.value = { ...plan.pointer };
  keys.value = { ...plan.keys };
  exportOptions.value = { ...plan.exportOptions };
  playheadMs.value = clamp(playheadMs.value, 0, safeDuration.value);
  if (selectedZoomId.value && !zooms.value.some((z) => z.id === selectedZoomId.value)) {
    selectedZoomId.value = null;
  }
}

function persistPlan() {
  const snapshot = clonePlan(currentPlan());
  emit('save-plan', snapshot);
  if (props.savePlan) {
    void props.savePlan(clonePlan(snapshot));
  }
}

function commitEdit(mutate: () => void) {
  const before = clonePlan(currentPlan());
  mutate();
  past.value = [...past.value.slice(-(MAX_HISTORY - 1)), before];
  future.value = [];
  persistPlan();
}

function undo() {
  const prev = past.value[past.value.length - 1];
  if (!prev) return;
  const current = clonePlan(currentPlan());
  past.value = past.value.slice(0, -1);
  future.value = [current, ...future.value.slice(0, MAX_HISTORY - 1)];
  applyPlan(prev);
  persistPlan();
}

function redo() {
  const next = future.value[0];
  if (!next) return;
  const current = clonePlan(currentPlan());
  future.value = future.value.slice(1);
  past.value = [...past.value.slice(-(MAX_HISTORY - 1)), current];
  applyPlan(next);
  persistPlan();
}

function zoomTrackState(): ZoomTrackState {
  return {
    enabled: zoomsEnabled.value,
    zooms: zooms.value,
    savedWhenDisabled: savedWhenDisabled.value,
  };
}

function applyZoomTrack(next: ZoomTrackState) {
  zoomsEnabled.value = next.enabled;
  zooms.value = next.zooms.map(cloneZoomBlock);
  savedWhenDisabled.value = next.savedWhenDisabled.map(cloneZoomBlock);
}

function nextZoomId(): string {
  let id = `zoom-${zoomCounter}`;
  zoomCounter += 1;
  while (zooms.value.some((z) => z.id === id) || savedWhenDisabled.value.some((z) => z.id === id)) {
    id = `zoom-${zoomCounter}`;
    zoomCounter += 1;
  }
  return id;
}

function formatTime(ms: number): string {
  const safe = Math.max(0, Number.isFinite(ms) ? ms : 0);
  const totalTenths = Math.round(safe / 100);
  const tenths = totalTenths % 10;
  const totalSeconds = Math.floor(totalTenths / 10);
  const seconds = totalSeconds % 60;
  const minutes = Math.floor(totalSeconds / 60);
  return `${minutes}:${String(seconds).padStart(2, '0')}.${tenths}`;
}

function stopPlaybackLoop() {
  if (rafId !== null && typeof cancelAnimationFrame === 'function') {
    cancelAnimationFrame(rafId);
  }
  rafId = null;
  lastFrameTs = null;
}

function stepPlayback(timestamp: number) {
  if (!playing.value) {
    stopPlaybackLoop();
    return;
  }
  if (lastFrameTs === null) {
    lastFrameTs = timestamp;
  }
  const dt = Math.max(0, Math.min(200, timestamp - lastFrameTs));
  lastFrameTs = timestamp;

  let next = playheadMs.value + dt * speed.value * shuttleRate.value;
  if (shuttleRate.value >= 0) {
    for (const c of realCuts.value) {
      if (next >= c.startMs && next < c.endMs) {
        next = c.endMs;
      }
    }
    if (next >= trimEndMs.value) {
      playheadMs.value = trimEndMs.value;
      playing.value = false;
      shuttleRate.value = 1;
      stopPlaybackLoop();
      return;
    }
  } else {
    for (let i = realCuts.value.length - 1; i >= 0; i -= 1) {
      const c = realCuts.value[i];
      if (c && next > c.startMs && next <= c.endMs) {
        next = c.startMs;
      }
    }
    if (next <= trimStartMs.value) {
      playheadMs.value = trimStartMs.value;
      playing.value = false;
      shuttleRate.value = 1;
      stopPlaybackLoop();
      return;
    }
  }

  playheadMs.value = clamp(next, trimStartMs.value, trimEndMs.value);
  if (typeof requestAnimationFrame === 'function') {
    rafId = requestAnimationFrame(stepPlayback);
  }
}

function startPlaybackLoop() {
  stopPlaybackLoop();
  if (playheadMs.value >= trimEndMs.value && shuttleRate.value >= 0) {
    playheadMs.value = trimStartMs.value;
  } else if (playheadMs.value <= trimStartMs.value && shuttleRate.value < 0) {
    playheadMs.value = trimEndMs.value;
  }
  if (typeof requestAnimationFrame === 'function') {
    rafId = requestAnimationFrame(stepPlayback);
  }
}

function togglePlay() {
  if (playing.value) {
    playing.value = false;
    shuttleRate.value = 1;
    stopPlaybackLoop();
  } else {
    shuttleRate.value = 1;
    playing.value = true;
    startPlaybackLoop();
  }
}

function doSplit() {
  const nextCuts = splitAt(timelineState.value, playheadMs.value);
  if (nextCuts.length === cuts.value.length) return;
  commitEdit(() => {
    cuts.value = nextCuts;
  });
}

function cutBounds(): TimeRange | null {
  const dur = safeDuration.value;
  if (dur <= 0 || trimEndMs.value <= trimStartMs.value) return null;
  if (markInMs.value !== null && markOutMs.value !== null && markInMs.value !== markOutMs.value) {
    return {
      startMs: Math.min(markInMs.value, markOutMs.value),
      endMs: Math.max(markInMs.value, markOutMs.value),
    };
  }
  const start = clamp(playheadMs.value, trimStartMs.value, trimEndMs.value);
  const proposedEnd = Math.min(trimEndMs.value, start + DEFAULT_CUT_SPAN_MS);
  if (proposedEnd > start) {
    return { startMs: start, endMs: proposedEnd };
  }
  const fallbackStart = Math.max(trimStartMs.value, trimEndMs.value - DEFAULT_CUT_SPAN_MS);
  return trimEndMs.value > fallbackStart ? { startMs: fallbackStart, endMs: trimEndMs.value } : null;
}

function doCut() {
  const range = cutBounds();
  if (!range) return;
  commitEdit(() => {
    const next = cutRange(timelineState.value, range.startMs, range.endMs);
    cuts.value = next.cuts;
    playheadMs.value = next.playheadMs;
    markInMs.value = null;
    markOutMs.value = null;
  });
}

function doAutoZooms() {
  if (!canAutoZoom.value) return;
  const generated = autoZooms(props.samples, safeDuration.value);
  const blocks: ZoomBlock[] = generated.map((win) => ({
    id: nextZoomId(),
    startMs: win.startMs,
    endMs: win.endMs,
    cx: win.cx,
    cy: win.cy,
    scale: clamp(win.scale, ZOOM_MIN_SCALE, ZOOM_MAX_SCALE),
    auto: true,
  }));
  commitEdit(() => {
    zoomsEnabled.value = true;
    zooms.value = enforceNoOverlap(blocks, safeDuration.value);
    savedWhenDisabled.value = [];
    selectedZoomId.value = zooms.value[0]?.id ?? null;
  });
  sidePanel.value = 'zooms';
}

function addZoomAtPlayhead() {
  if (safeDuration.value <= 0) return;
  const startMs = clamp(playheadMs.value, 0, Math.max(0, safeDuration.value - 200));
  const endMs = clamp(startMs + DEFAULT_ZOOM_DURATION_MS, startMs + 1, safeDuration.value);
  const focus =
    effectiveHasPointer.value && props.samples.length > 0
      ? smoothPointerAt(playheadMs.value, props.samples, pointer.value.smoothness)
      : { x: 0.5, y: 0.5 };
  const block: ZoomBlock = {
    id: nextZoomId(),
    startMs,
    endMs,
    cx: focus.x,
    cy: focus.y,
    scale: DEFAULT_ZOOM_SCALE,
    auto: false,
  };
  commitEdit(() => {
    const base = zoomsEnabled.value ? zoomTrackState() : setZoomsEnabled(zoomTrackState(), true);
    applyZoomTrack(addZoom(base, block, safeDuration.value));
    selectedZoomId.value = block.id;
  });
}

function toggleZoomsEnabled(event: Event) {
  const checked = (event.target as HTMLInputElement).checked;
  commitEdit(() => {
    applyZoomTrack(setZoomsEnabled(zoomTrackState(), checked));
  });
}

function selectZoom(block: ZoomBlock) {
  selectedZoomId.value = block.id;
  playheadMs.value = block.startMs;
}

function setZoomScale(id: string, value: number) {
  commitEdit(() => {
    applyZoomTrack(updateZoom(zoomTrackState(), id, { scale: value }, safeDuration.value));
  });
}

function deleteZoom(id: string) {
  commitEdit(() => {
    applyZoomTrack(removeZoom(zoomTrackState(), id));
    if (selectedZoomId.value === id) {
      selectedZoomId.value = null;
    }
  });
}

function setSpeed(nextSpeed: number) {
  const clamped = clamp(nextSpeed, MIN_SPEED, MAX_SPEED);
  if (clamped === speed.value) return;
  commitEdit(() => {
    speed.value = clamped;
  });
}

function updateTrimStart(value: number) {
  const next = clamp(value, 0, trimEndMs.value);
  if (next === trimStartMs.value) return;
  commitEdit(() => {
    trimStartMs.value = next;
    if (playheadMs.value < next) playheadMs.value = next;
  });
}

function updateTrimEnd(value: number) {
  const next = clamp(value, trimStartMs.value, safeDuration.value);
  if (next === trimEndMs.value) return;
  commitEdit(() => {
    trimEndMs.value = next;
    if (playheadMs.value > next) playheadMs.value = next;
  });
}

function updatePointer(patch: Partial<PointerSettings>) {
  commitEdit(() => {
    pointer.value = { ...pointer.value, ...patch };
  });
}

function updateKeys(patch: Partial<KeySettings>) {
  commitEdit(() => {
    keys.value = { ...keys.value, ...patch };
  });
}

function onExportOptionsChange(next: ExportOptions) {
  exportOptions.value = { ...next };
  persistPlan();
}

function onExportStart() {
  emit('export', {
    plan: clonePlan(currentPlan()),
    options: { ...exportOptions.value },
  });
}

function toggleExportPanel() {
  sidePanel.value = sidePanel.value === 'export' ? 'zooms' : 'export';
}

function scrubFromEvent(event: PointerEvent) {
  const el = timelineTrack.value;
  if (!el || safeDuration.value <= 0) return;
  const rect = el.getBoundingClientRect();
  if (rect.width <= 0) return;
  const ratio = clamp((event.clientX - rect.left) / rect.width, 0, 1);
  playheadMs.value = ratio * safeDuration.value;
}

function onTrackPointerDown(event: PointerEvent) {
  scrubbing = true;
  (event.currentTarget as HTMLElement | null)?.setPointerCapture?.(event.pointerId);
  scrubFromEvent(event);
}

function onTrackPointerMove(event: PointerEvent) {
  if (!scrubbing) return;
  scrubFromEvent(event);
}

function onTrackPointerUp() {
  scrubbing = false;
}

function isEditableTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  const tag = target.tagName;
  return tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT' || target.isContentEditable;
}

function handleShortcut(event: KeyboardEvent) {
  if (handledKeys.has(event) || event.defaultPrevented || isEditableTarget(event.target)) return;

  const keyLower = event.key.toLowerCase();
  if ((event.ctrlKey || event.metaKey) && !event.altKey && keyLower === 'z') {
    handledKeys.add(event);
    event.preventDefault();
    if (event.shiftKey) {
      redo();
    } else {
      undo();
    }
    return;
  }

  if (event.ctrlKey || event.metaKey || event.altKey) return;

  const result = handleTimelineKey(timelineState.value, event.key);
  if (!result) return;

  handledKeys.add(event);
  event.preventDefault();

  playheadMs.value = result.state.playheadMs;
  markInMs.value = result.state.markInMs;
  markOutMs.value = result.state.markOutMs;

  switch (result.action) {
    case 'toggle-play':
      togglePlay();
      break;
    case 'pause':
      playing.value = false;
      shuttleRate.value = 1;
      stopPlaybackLoop();
      break;
    case 'shuttle-back':
      shuttleRate.value = shuttleRate.value < 0 ? Math.max(-4, shuttleRate.value * 2) : -1;
      playing.value = true;
      startPlaybackLoop();
      break;
    case 'shuttle-forward':
      shuttleRate.value = playing.value && shuttleRate.value > 0 ? Math.min(4, shuttleRate.value * 2) : 1;
      playing.value = true;
      startPlaybackLoop();
      break;
    default:
      break;
  }
}

function previewDimensions(): { w: number; h: number } {
  const srcW = Number.isFinite(props.width) && props.width > 0 ? props.width : 1280;
  const srcH = Number.isFinite(props.height) && props.height > 0 ? props.height : 720;
  const scale = Math.min(PREVIEW_MAX_WIDTH / srcW, PREVIEW_MAX_HEIGHT / srcH, 1);
  return {
    w: Math.max(160, Math.round(srcW * scale)),
    h: Math.max(90, Math.round(srcH * scale)),
  };
}

function drawPreview() {
  const canvas = previewCanvas.value;
  if (!canvas) return;
  let ctx: CanvasRenderingContext2D | null = null;
  try {
    ctx = canvas.getContext('2d');
  } catch {
    ctx = null;
  }
  if (!ctx) return;

  const { w, h } = previewDimensions();
  if (canvas.width !== w) canvas.width = w;
  if (canvas.height !== h) canvas.height = h;

  const vp = currentViewport.value;

  ctx.clearRect(0, 0, w, h);
  ctx.fillStyle = '#141b1f';
  ctx.fillRect(0, 0, w, h);

  // Map normalised frame coordinates through the active viewport rectangle.
  ctx.save();
  ctx.beginPath();
  ctx.rect(0, 0, w, h);
  ctx.clip();

  const toCanvasX = (nx: number) => ((nx - vp.left) / vp.width) * w;
  const toCanvasY = (ny: number) => ((ny - vp.top) / vp.height) * h;

  ctx.fillStyle = '#202b32';
  ctx.fillRect(toCanvasX(0), toCanvasY(0), w / vp.width, h / vp.height);

  ctx.strokeStyle = 'rgb(255 255 255 / 0.08)';
  ctx.lineWidth = 1;
  for (let i = 1; i < 4; i += 1) {
    const gx = toCanvasX(i * 0.25);
    const gy = toCanvasY(i * 0.25);
    ctx.beginPath();
    ctx.moveTo(gx, 0);
    ctx.lineTo(gx, h);
    ctx.stroke();
    ctx.beginPath();
    ctx.moveTo(0, gy);
    ctx.lineTo(w, gy);
    ctx.stroke();
  }

  // Subtle viewport border showing the zoomed frame extent.
  ctx.strokeStyle = 'rgb(78 217 138 / 0.35)';
  ctx.lineWidth = 2;
  ctx.strokeRect(toCanvasX(0.06), toCanvasY(0.08), (0.88 / vp.width) * w, (0.84 / vp.height) * h);

  if (effectiveHasPointer.value && props.samples.length > 0) {
    const pt = smoothPointerAt(playheadMs.value, props.samples, pointer.value.smoothness);
    const px = toCanvasX(pt.x);
    const py = toCanvasY(pt.y);
    const radius = 6 * pointer.value.size;

    if (pt.click && pointer.value.clickEffect) {
      ctx.beginPath();
      ctx.arc(px, py, radius * 2.4, 0, Math.PI * 2);
      ctx.strokeStyle = 'rgb(78 217 138 / 0.85)';
      ctx.lineWidth = 2.5;
      ctx.stroke();
    }

    ctx.beginPath();
    ctx.arc(px, py, radius, 0, Math.PI * 2);
    ctx.fillStyle = '#4ed98a';
    ctx.fill();
    ctx.strokeStyle = '#0b1512';
    ctx.lineWidth = 2;
    ctx.stroke();
  }

  if (controls.value.showKeys && keys.value.show) {
    const badgeW = Math.round(112 * keys.value.size);
    const badgeH = Math.round(28 * keys.value.size);
    const pad = 16;
    const bx =
      keys.value.position === 'bottom-left' ? pad : keys.value.position === 'bottom-right' ? w - badgeW - pad : (w - badgeW) / 2;
    const by = keys.value.position === 'top' ? pad : h - badgeH - pad;
    ctx.fillStyle = 'rgb(17 24 28 / 0.82)';
    ctx.fillRect(bx, by, badgeW, badgeH);
    ctx.strokeStyle = 'rgb(255 255 255 / 0.2)';
    ctx.lineWidth = 1;
    ctx.strokeRect(bx, by, badgeW, badgeH);
  }

  if (isCutAtPlayhead.value) {
    ctx.fillStyle = 'rgb(179 38 30 / 0.28)';
    ctx.fillRect(0, 0, w, h);
  }

  ctx.restore();
}

watch(
  [
    playheadMs,
    () => props.width,
    () => props.height,
    () => props.samples,
    zoomsEnabled,
    zooms,
    pointer,
    keys,
    effectiveHasPointer,
    () => props.hasKeyTrack,
    isCutAtPlayhead,
  ],
  () => {
    drawPreview();
  },
  { deep: true },
);

onMounted(() => {
  window.addEventListener('keydown', handleShortcut);
  drawPreview();
});

onBeforeUnmount(() => {
  window.removeEventListener('keydown', handleShortcut);
  stopPlaybackLoop();
});
</script>

<template>
  <div class="studio-view" :aria-labelledby="titleId" @keydown="handleShortcut">
    <header class="studio-header">
      <div class="header-title-group">
        <h1 :id="titleId" class="studio-title">{{ title }}</h1>
        <span class="header-note">Original kept unchanged</span>
      </div>
      <div class="header-actions">
        <button
          type="button"
          class="btn btn-secondary btn-compact"
          :disabled="!canUndo"
          aria-label="Undo"
          title="Undo (Ctrl+Z)"
          @click="undo"
        >
          Undo
        </button>
        <button
          type="button"
          class="btn btn-secondary btn-compact"
          :disabled="!canRedo"
          aria-label="Redo"
          title="Redo (Ctrl+Shift+Z)"
          @click="redo"
        >
          Redo
        </button>
        <button type="button" class="btn btn-secondary btn-compact" aria-label="Close studio" @click="emit('close')">
          Close
        </button>
      </div>
    </header>

    <div class="studio-toolbar" role="toolbar" aria-label="Studio tools">
      <button type="button" class="btn btn-primary btn-compact" :aria-pressed="playing" @click="togglePlay">
        {{ playing ? 'Pause' : 'Play' }}
      </button>
      <button
        type="button"
        class="btn btn-secondary btn-compact"
        :disabled="safeDuration <= 0"
        title="Split at playhead"
        @click="doSplit"
      >
        Split
      </button>
      <button
        type="button"
        class="btn btn-secondary btn-compact"
        :disabled="!cutBounds()"
        title="Cut marked range or segment at playhead"
        @click="doCut"
      >
        Cut
      </button>
      <button
        type="button"
        class="btn btn-secondary btn-compact"
        :disabled="!canAutoZoom"
        :title="canAutoZoom ? 'Add zooms around clicks' : 'Needs a pointer track'"
        @click="doAutoZooms"
      >
        Auto zooms
      </button>
      <button
        type="button"
        class="btn btn-secondary btn-compact toolbar-export"
        :class="{ active: sidePanel === 'export' }"
        :aria-pressed="sidePanel === 'export'"
        @click="toggleExportPanel"
      >
        Export
      </button>
    </div>

    <div class="studio-body">
      <main class="studio-main">
        <div class="preview-stage">
          <div class="preview-frame">
            <canvas ref="previewCanvas" class="preview-canvas" role="img" :aria-label="`Preview of ${title}`" />
            <span v-if="currentViewport.scale > 1.01" class="viewport-badge" aria-live="polite">
              {{ currentViewport.scale.toFixed(1) }}×
            </span>
            <span v-if="isCutAtPlayhead" class="cut-badge">Skipped in output</span>
          </div>
          <div class="preview-meta">
            <span class="time-readout">{{ formatTime(playheadMs) }} / {{ formatTime(safeDuration) }}</span>
            <span class="meta-detail">Output {{ formatTime(outDurationMs) }} · {{ speed }}×</span>
          </div>
        </div>

        <section class="timeline-section" aria-label="Timeline">
          <div
            ref="timelineTrack"
            class="timeline-track"
            @pointerdown="onTrackPointerDown"
            @pointermove="onTrackPointerMove"
            @pointerup="onTrackPointerUp"
            @pointercancel="onTrackPointerUp"
          >
            <div class="trim-shade" :style="{ left: '0%', width: `${trimStartPct}%` }" />
            <div class="trim-shade" :style="{ left: `${trimEndPct}%`, width: `${100 - trimEndPct}%` }" />
            <div
              v-for="(cut, idx) in realCuts"
              :key="`cut-${idx}-${cut.startMs}`"
              class="cut-block"
              :style="{
                left: `${percentOf(cut.startMs)}%`,
                width: `${Math.max(0.5, percentOf(cut.endMs) - percentOf(cut.startMs))}%`,
              }"
            />
            <div
              v-for="(marker, idx) in splitMarkers"
              :key="`split-${idx}-${marker.startMs}`"
              class="split-marker"
              :style="{ left: `${percentOf(marker.startMs)}%` }"
            />
            <button
              v-for="block in zooms"
              :key="block.id"
              type="button"
              class="zoom-block"
              :class="{ muted: !zoomsEnabled, selected: selectedZoomId === block.id }"
              :style="{
                left: `${percentOf(block.startMs)}%`,
                width: `${Math.max(1.5, percentOf(block.endMs) - percentOf(block.startMs))}%`,
              }"
              :aria-label="`Zoom ${block.scale.toFixed(1)}× from ${formatTime(block.startMs)} to ${formatTime(block.endMs)}`"
              @pointerdown.stop
              @click.stop="selectZoom(block)"
            >
              <span>{{ block.scale.toFixed(1) }}×</span>
            </button>
            <div v-if="markInMs !== null" class="mark-marker mark-in" :style="{ left: `${percentOf(markInMs)}%` }" />
            <div v-if="markOutMs !== null" class="mark-marker mark-out" :style="{ left: `${percentOf(markOutMs)}%` }" />
            <div class="playhead" :style="{ left: `${playheadPct}%` }" />
          </div>
          <input
            class="timeline-range"
            type="range"
            min="0"
            :max="Math.max(1, safeDuration)"
            step="10"
            :value="playheadMs"
            aria-label="Playhead position"
            @input="playheadMs = clamp(Number(($event.target as HTMLInputElement).value), 0, safeDuration)"
          />
        </section>
      </main>

      <aside class="studio-side" aria-label="Studio settings">
        <div class="panel-tabs" role="tablist" aria-label="Side panel">
          <button
            type="button"
            role="tab"
            class="panel-tab"
            :class="{ active: sidePanel === 'zooms' }"
            :aria-selected="sidePanel === 'zooms'"
            @click="sidePanel = 'zooms'"
          >
            {{ zoomsPanelLabel }}
          </button>
          <button
            type="button"
            role="tab"
            class="panel-tab"
            :class="{ active: sidePanel === 'export' }"
            :aria-selected="sidePanel === 'export'"
            @click="sidePanel = 'export'"
          >
            Export
          </button>
        </div>

        <ExportPanel
          v-if="sidePanel === 'export'"
          :duration-ms="outDurationMs"
          :width="width"
          :height="height"
          :model-value="exportOptions"
          @update:model-value="onExportOptionsChange"
          @start="onExportStart"
        />

        <section v-else class="inspector-panel" :aria-label="zoomsPanelLabel">
          <div class="inspector-group">
            <h2 class="group-title">Playback &amp; trim</h2>
            <div class="speed-row">
              <label :for="speedId" class="field-label">Speed</label>
              <div class="preset-row">
                <button
                  v-for="preset in SPEED_PRESETS"
                  :key="preset"
                  type="button"
                  class="chip"
                  :class="{ active: speed === preset }"
                  @click="setSpeed(preset)"
                >
                  {{ preset }}×
                </button>
              </div>
              <input
                :id="speedId"
                type="range"
                :min="MIN_SPEED"
                :max="MAX_SPEED"
                step="0.25"
                :value="speed"
                aria-label="Playback speed"
                @change="setSpeed(Number(($event.target as HTMLInputElement).value))"
              />
            </div>

            <div class="trim-grid">
              <label :for="trimStartId" class="field">
                <span class="field-label">Trim start (s)</span>
                <input
                  :id="trimStartId"
                  class="num-input"
                  type="number"
                  min="0"
                  :max="trimEndMs / 1000"
                  step="0.1"
                  :value="Number((trimStartMs / 1000).toFixed(1))"
                  @change="updateTrimStart(Number(($event.target as HTMLInputElement).value) * 1000)"
                />
              </label>
              <label :for="trimEndId" class="field">
                <span class="field-label">Trim end (s)</span>
                <input
                  :id="trimEndId"
                  class="num-input"
                  type="number"
                  :min="trimStartMs / 1000"
                  :max="safeDuration / 1000"
                  step="0.1"
                  :value="Number((trimEndMs / 1000).toFixed(1))"
                  @change="updateTrimEnd(Number(($event.target as HTMLInputElement).value) * 1000)"
                />
              </label>
            </div>
          </div>

          <div class="inspector-group">
            <div class="group-header">
              <h2 class="group-title">Zooms</h2>
              <label class="toggle-label">
                <input type="checkbox" :checked="zoomsEnabled" @change="toggleZoomsEnabled" />
                <span>On</span>
              </label>
            </div>

            <button
              type="button"
              class="btn btn-secondary btn-compact full-width"
              :disabled="safeDuration <= 0"
              @click="addZoomAtPlayhead"
            >
              Add zoom here
            </button>

            <p v-if="zooms.length === 0 && zoomsEnabled" class="empty-hint">
              No zooms yet. Add one at the playhead{{ canAutoZoom ? ' or run Auto zooms.' : '.' }}
            </p>
            <p v-else-if="!zoomsEnabled" class="empty-hint">Zooms are turned off. Turn them on to restore them.</p>

            <ul v-else class="zoom-list">
              <li v-for="block in zooms" :key="block.id" class="zoom-item" :class="{ selected: selectedZoomId === block.id }">
                <div class="zoom-item-head">
                  <button type="button" class="zoom-jump" @click="selectZoom(block)">
                    {{ formatTime(block.startMs) }} – {{ formatTime(block.endMs) }}
                  </button>
                  <button
                    type="button"
                    class="btn-link danger"
                    :aria-label="`Remove zoom at ${formatTime(block.startMs)}`"
                    @click="deleteZoom(block.id)"
                  >
                    Remove
                  </button>
                </div>
                <label class="slider-field">
                  <span class="field-label">Scale {{ block.scale.toFixed(1) }}×</span>
                  <input
                    type="range"
                    :min="ZOOM_MIN_SCALE"
                    :max="ZOOM_MAX_SCALE"
                    step="0.1"
                    :value="block.scale"
                    :aria-label="`Zoom scale for ${formatTime(block.startMs)}`"
                    @change="setZoomScale(block.id, Number(($event.target as HTMLInputElement).value))"
                  />
                </label>
              </li>
            </ul>
          </div>

          <div v-if="controls.showPointer" class="inspector-group" data-testid="pointer-controls">
            <h2 class="group-title">Pointer</h2>
            <label :for="pointerSizeId" class="slider-field">
              <span class="field-label">Size {{ pointer.size.toFixed(1) }}×</span>
              <input
                :id="pointerSizeId"
                type="range"
                min="0.5"
                max="2.5"
                step="0.1"
                :value="pointer.size"
                @change="updatePointer({ size: Number(($event.target as HTMLInputElement).value) })"
              />
            </label>
            <label :for="pointerSmoothId" class="slider-field">
              <span class="field-label">Smoothness {{ Math.round(pointer.smoothness * 100) }}%</span>
              <input
                :id="pointerSmoothId"
                type="range"
                min="0"
                max="1"
                step="0.05"
                :value="pointer.smoothness"
                @change="updatePointer({ smoothness: Number(($event.target as HTMLInputElement).value) })"
              />
            </label>
            <label class="toggle-label">
              <input
                type="checkbox"
                :checked="pointer.clickEffect"
                @change="updatePointer({ clickEffect: ($event.target as HTMLInputElement).checked })"
              />
              <span>Click highlight</span>
            </label>
            <label class="toggle-label">
              <input
                type="checkbox"
                :checked="pointer.hideWhenResting"
                @change="updatePointer({ hideWhenResting: ($event.target as HTMLInputElement).checked })"
              />
              <span>Hide when resting</span>
            </label>
          </div>

          <div v-if="controls.showKeys" class="inspector-group" data-testid="key-controls">
            <h2 class="group-title">Keystrokes</h2>
            <label class="toggle-label">
              <input
                type="checkbox"
                :checked="keys.show"
                @change="updateKeys({ show: ($event.target as HTMLInputElement).checked })"
              />
              <span>Show keystrokes</span>
            </label>
            <label :for="keyPosId" class="field">
              <span class="field-label">Position</span>
              <select
                :id="keyPosId"
                class="num-input"
                :value="keys.position"
                @change="updateKeys({ position: ($event.target as HTMLSelectElement).value as KeyPosition })"
              >
                <option v-for="pos in KEY_POSITIONS" :key="pos.id" :value="pos.id">{{ pos.label }}</option>
              </select>
            </label>
            <label :for="keySizeId" class="slider-field">
              <span class="field-label">Size {{ keys.size.toFixed(1) }}×</span>
              <input
                :id="keySizeId"
                type="range"
                min="0.6"
                max="2"
                step="0.1"
                :value="keys.size"
                @change="updateKeys({ size: Number(($event.target as HTMLInputElement).value) })"
              />
            </label>
          </div>
        </section>
      </aside>
    </div>
  </div>
</template>

<style scoped>
.studio-view {
  display: flex;
  flex-direction: column;
  height: 100%;
  min-height: 0;
  background: var(--canvas);
  color: var(--ink);
}

.studio-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--gap-3);
  padding: var(--gap-2) var(--gap-4);
  border-bottom: 1px solid var(--line);
  background: var(--panel);
}

.header-title-group {
  display: flex;
  align-items: baseline;
  gap: var(--gap-3);
  min-width: 0;
}

.studio-title {
  margin: 0;
  font-size: var(--text-l);
  font-weight: 600;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.header-note {
  color: var(--muted);
  font-size: var(--text-s);
  white-space: nowrap;
}

.header-actions {
  display: flex;
  align-items: center;
  gap: var(--gap-2);
  flex-shrink: 0;
}

.studio-toolbar {
  display: flex;
  align-items: center;
  gap: var(--gap-2);
  padding: var(--gap-2) var(--gap-4);
  border-bottom: 1px solid var(--line);
  background: var(--raised);
  flex-wrap: nowrap;
  overflow-x: auto;
}

.toolbar-export {
  margin-left: auto;
}

.toolbar-export.active {
  border-color: var(--action);
  background: var(--tint);
  color: var(--tint-ink);
}

.studio-body {
  flex: 1;
  min-height: 0;
  display: grid;
  grid-template-columns: minmax(0, 1fr) 300px;
  gap: var(--gap-3);
  padding: var(--gap-3) var(--gap-4);
}

@media (max-width: 900px) {
  .studio-body {
    grid-template-columns: 1fr;
    overflow-y: auto;
  }
}

.studio-main {
  display: flex;
  flex-direction: column;
  gap: var(--gap-3);
  min-width: 0;
  min-height: 0;
}

.preview-stage {
  flex: 1;
  min-height: 220px;
  display: flex;
  flex-direction: column;
  gap: var(--gap-2);
  padding: var(--gap-3);
  border: 1px solid var(--line);
  border-radius: var(--r-l);
  background: var(--stage);
}

.preview-frame {
  position: relative;
  flex: 1;
  min-height: 180px;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--r);
  overflow: hidden;
  background: #141b1f;
}

.preview-canvas {
  max-width: 100%;
  max-height: 100%;
  width: auto;
  height: auto;
  display: block;
}

.viewport-badge,
.cut-badge {
  position: absolute;
  top: var(--gap-2);
  padding: 2px var(--gap-2);
  border-radius: 9999px;
  font-size: var(--text-s);
  font-weight: 600;
}

.viewport-badge {
  right: var(--gap-2);
  background: rgb(17 24 28 / 0.78);
  color: #ffffff;
}

.cut-badge {
  left: var(--gap-2);
  background: var(--danger);
  color: #ffffff;
}

.preview-meta {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--gap-3);
  font-size: var(--text-s);
}

.time-readout {
  font-weight: 600;
  font-variant-numeric: tabular-nums;
}

.meta-detail {
  color: var(--muted);
  font-variant-numeric: tabular-nums;
}

.timeline-section {
  display: flex;
  flex-direction: column;
  gap: var(--gap-2);
  padding: var(--gap-3);
  border: 1px solid var(--line);
  border-radius: var(--r-l);
  background: var(--panel);
  box-shadow: var(--shadow-1);
}

.timeline-track {
  position: relative;
  height: 44px;
  border: 1px solid var(--line);
  border-radius: var(--r-s);
  background: var(--sunken);
  overflow: hidden;
  cursor: pointer;
  touch-action: none;
}

.trim-shade {
  position: absolute;
  top: 0;
  bottom: 0;
  background: rgb(27 38 59 / 0.18);
  pointer-events: none;
}

.cut-block {
  position: absolute;
  top: 0;
  bottom: 0;
  background: repeating-linear-gradient(
    -45deg,
    rgb(179 38 30 / 0.35),
    rgb(179 38 30 / 0.35) 4px,
    rgb(179 38 30 / 0.18) 4px,
    rgb(179 38 30 / 0.18) 8px
  );
  pointer-events: none;
}

.split-marker {
  position: absolute;
  top: 0;
  bottom: 0;
  width: 2px;
  background: var(--ink);
  opacity: 0.55;
  pointer-events: none;
}

.zoom-block {
  position: absolute;
  top: 8px;
  bottom: 8px;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 0 4px;
  border: 1px solid var(--action);
  border-radius: 4px;
  background: var(--tint);
  color: var(--tint-ink);
  font-size: 11px;
  font-weight: 600;
  overflow: hidden;
  white-space: nowrap;
  cursor: pointer;
}

.zoom-block.muted {
  opacity: 0.45;
  border-style: dashed;
}

.zoom-block.selected {
  box-shadow: 0 0 0 2px var(--focus);
}

.mark-marker {
  position: absolute;
  top: 0;
  bottom: 0;
  width: 2px;
  pointer-events: none;
}

.mark-in {
  background: var(--action);
}

.mark-out {
  background: var(--warn);
}

.playhead {
  position: absolute;
  top: -1px;
  bottom: -1px;
  width: 2px;
  background: var(--action);
  pointer-events: none;
}

.timeline-range {
  width: 100%;
  accent-color: var(--action);
}

.studio-side {
  display: flex;
  flex-direction: column;
  gap: var(--gap-2);
  min-width: 0;
  min-height: 0;
  overflow-y: auto;
}

.panel-tabs {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 2px;
  padding: 2px;
  border: 1px solid var(--line);
  border-radius: var(--r);
  background: var(--sunken);
}

.panel-tab {
  min-height: 30px;
  padding: 0 var(--gap-2);
  border: 0;
  border-radius: calc(var(--r) - 2px);
  background: transparent;
  color: var(--muted);
  font: inherit;
  font-size: var(--text-s);
  font-weight: 600;
  cursor: pointer;
}

.panel-tab.active {
  background: var(--panel);
  color: var(--ink);
  box-shadow: var(--shadow-1);
}

.panel-tab:focus-visible {
  outline: 2px solid var(--focus);
  outline-offset: 1px;
}

.inspector-panel {
  display: flex;
  flex-direction: column;
  gap: var(--gap-3);
  padding: var(--gap-3);
  border: 1px solid var(--line);
  border-radius: var(--r-l);
  background: var(--panel);
  box-shadow: var(--shadow-1);
}

.inspector-group {
  display: flex;
  flex-direction: column;
  gap: var(--gap-2);
  padding-bottom: var(--gap-3);
  border-bottom: 1px solid var(--line);
}

.inspector-group:last-child {
  padding-bottom: 0;
  border-bottom: 0;
}

.group-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--gap-2);
}

.group-title {
  margin: 0;
  font-size: var(--text-m);
  font-weight: 600;
}

.speed-row,
.field,
.slider-field {
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.field-label {
  color: var(--muted);
  font-size: var(--text-s);
  font-weight: 500;
}

.preset-row {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 4px;
}

.chip {
  min-height: 26px;
  border: 1px solid var(--line);
  border-radius: var(--r-s);
  background: var(--raised);
  color: var(--ink);
  font: inherit;
  font-size: var(--text-s);
  font-weight: 600;
  cursor: pointer;
}

.chip.active {
  border-color: var(--action);
  background: var(--tint);
  color: var(--tint-ink);
}

.trim-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: var(--gap-2);
}

.num-input {
  width: 100%;
  min-height: 30px;
  padding: 0 var(--gap-2);
  border: 1px solid var(--line);
  border-radius: var(--r-s);
  background: var(--raised);
  color: var(--ink);
  font: inherit;
  font-size: var(--text-s);
}

.toggle-label {
  display: inline-flex;
  align-items: center;
  gap: var(--gap-2);
  font-size: var(--text-s);
  cursor: pointer;
}

.empty-hint {
  margin: 0;
  color: var(--muted);
  font-size: var(--text-s);
  line-height: 1.4;
}

.zoom-list {
  display: flex;
  flex-direction: column;
  gap: var(--gap-2);
  margin: 0;
  padding: 0;
  list-style: none;
}

.zoom-item {
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding: var(--gap-2);
  border: 1px solid var(--line);
  border-radius: var(--r-s);
  background: var(--raised);
}

.zoom-item.selected {
  border-color: var(--action);
}

.zoom-item-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--gap-2);
}

.zoom-jump,
.btn-link {
  padding: 0;
  border: 0;
  background: transparent;
  color: var(--ink);
  font: inherit;
  font-size: var(--text-s);
  font-weight: 600;
  cursor: pointer;
}

.btn-link.danger {
  color: var(--danger);
}

.btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--r-s);
  font: inherit;
  font-size: var(--text);
  font-weight: 600;
  cursor: pointer;
  transition:
    background-color var(--fast) var(--ease),
    border-color var(--fast) var(--ease),
    opacity var(--fast) var(--ease);
}

.btn-compact {
  min-height: 30px;
  padding: 0 var(--gap-3);
  white-space: nowrap;
}

.full-width {
  width: 100%;
}

.btn:focus-visible,
.chip:focus-visible,
.zoom-block:focus-visible,
.zoom-jump:focus-visible,
.btn-link:focus-visible,
.num-input:focus-visible {
  outline: 2px solid var(--focus);
  outline-offset: 2px;
}

.btn:disabled {
  cursor: not-allowed;
  opacity: 0.55;
}

.btn-primary {
  border: 1px solid var(--action);
  background: var(--action);
  color: var(--on-action);
}

.btn-primary:not(:disabled):hover {
  background: var(--action-hover);
  border-color: var(--action-hover);
}

.btn-secondary {
  border: 1px solid var(--line-strong);
  background: var(--raised);
  color: var(--ink);
}

.btn-secondary:not(:disabled):hover {
  background: var(--sunken);
}
</style>
