<script setup lang="ts">
/** Frozen screen overlay for choosing and adjusting a capture area in real pixels. */
import { computed, onBeforeUnmount, onMounted, ref } from 'vue';
import { native, nativeOverlayDone } from '@/lib/bridge';
import { mediaUrl } from '@/lib/clip';
import {
  HANDLES,
  clampRect,
  formatRealSize,
  moveRect,
  rectFromDrag,
  resizeRect,
  toRealPixels,
  type Bounds,
  type Handle,
  type Rect,
} from './area';
import {
  MAGNIFIER_GRID,
  OVERLAY_DELAYS,
  SNAP_DISTANCE,
  applyExactSize,
  constrainSquare,
  hitWindow,
  isOverlayDelay,
  isOverlayMode,
  loadOverlayState,
  nudgeRect,
  parseExactSize,
  rememberOverlayState,
  sampleGrid,
  shouldSkipForSameArea,
  snapPoint,
  snapRect,
  visibleModes,
  type OverlayDelay,
  type OverlayMode,
  type StorageLike,
  type WindowRect,
} from './controls';
import { formatColour, measureRuler, pushRecentColour, type ColourFormat } from './tools';

interface OverlayRefreshPayload {
  token: string;
  mode: string;
  scale: number;
  originX: number;
  originY: number;
  width: number;
  height: number;
}

interface StillPixels {
  data: Uint8ClampedArray;
  width: number;
  height: number;
}

const props = withDefaults(
  defineProps<{
    windows?: WindowRect[];
    initialMode?: OverlayMode;
    initialLastArea?: Rect | null;
    storage?: StorageLike | null;
  }>(),
  {
    windows: () => [],
    initialMode: undefined,
    initialLastArea: undefined,
    storage: undefined,
  },
);

const handleLabels: Record<Handle, string> = {
  nw: 'Resize top-left corner',
  n: 'Resize top edge',
  ne: 'Resize top-right corner',
  e: 'Resize right edge',
  se: 'Resize bottom-right corner',
  s: 'Resize bottom edge',
  sw: 'Resize bottom-left corner',
  w: 'Resize left edge',
};

function readNumber(params: URLSearchParams, key: string, fallback: number): number {
  const raw = params.get(key);
  if (raw === null || raw === '') return fallback;
  const parsed = Number(raw);
  return Number.isFinite(parsed) ? parsed : fallback;
}

function readInitial(): OverlayRefreshPayload {
  const params = new URLSearchParams(window.location.search);
  const scale = readNumber(params, 'scale', 1);
  return {
    token: params.get('token') ?? '',
    mode: params.get('mode') ?? '',
    scale: scale > 0 ? scale : 1,
    originX: readNumber(params, 'originX', 0),
    originY: readNumber(params, 'originY', 0),
    width: readNumber(params, 'w', 0),
    height: readNumber(params, 'h', 0),
  };
}

const initial = readInitial();
const stored = loadOverlayState(props.storage);
const hasWindows = computed(() => props.windows.length > 0);
const modes = computed(() => visibleModes(hasWindows.value));

function resolveMode(candidate: string | undefined, fallback: OverlayMode): OverlayMode {
  const next = isOverlayMode(candidate) ? candidate : fallback;
  if (next === 'window' && props.windows.length === 0) return 'area';
  return next;
}

const root = ref<HTMLElement | null>(null);
const stillImg = ref<HTMLImageElement | null>(null);
const token = ref(initial.token);
const mode = ref<OverlayMode>(resolveMode(props.initialMode ?? (initial.mode || undefined), stored.mode));
const delay = ref<OverlayDelay>(stored.delay);
const lastArea = ref<Rect | null>(props.initialLastArea !== undefined ? props.initialLastArea : stored.area);
const scale = ref(initial.scale);
const originX = ref(initial.originX);
const originY = ref(initial.originY);
const physicalWidth = ref(initial.width);
const physicalHeight = ref(initial.height);

const selection = ref<Rect | null>(null);
const hoveredWindow = ref<WindowRect | null>(null);
const snappedX = ref<number | null>(null);
const snappedY = ref<number | null>(null);
const submitted = ref(false);

const exactSizeText = ref('');
const sizeError = ref('');
const colourFormat = ref<ColourFormat>('hex');
const recentColours = ref<string[]>([]);

function cycleColourFormat() {
  const order: ColourFormat[] = ['hex', 'rgb', 'hsl'];
  const idx = order.indexOf(colourFormat.value);
  colourFormat.value = order[(idx + 1) % order.length] ?? 'hex';
}
function hexToRgbTuple(hex: string): [number, number, number] | null {
  const clean = hex.replace(/^#/, '');
  if (clean.length !== 6) return null;
  const n = Number.parseInt(clean, 16);
  if (!Number.isFinite(n)) return null;
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
}
function copyMagnifierColour() {
  const hex = magnifierSample.value?.centerHex;
  if (!hex) return;
  const rgb = hexToRgbTuple(hex);
  const formatted = rgb ? formatColour(rgb, colourFormat.value) : hex;
  recentColours.value = pushRecentColour(recentColours.value, hex);
  void navigator.clipboard?.writeText?.(formatted).catch(() => undefined);
}
const rulerLabel = computed(() => {
  const s = selection.value;
  if (!s) return '';
  return measureRuler(s.x, s.y, s.x + s.width, s.y + s.height, scale.value).label;
});

const pointerVisible = ref(false);
const pointerX = ref(0);
const pointerY = ref(0);
const stillPixels = ref<StillPixels | null>(null);

interface DragState {
  kind: 'draw' | 'move' | 'resize';
  handle: Handle | null;
  startX: number;
  startY: number;
  originRect: Rect | null;
  pointerId: number;
}
let drag: DragState | null = null;
let stopListen: (() => void) | undefined;

const stillSrc = computed(() => (token.value ? mediaUrl(`still/${token.value}`) : ''));

const logicalBounds = computed<Bounds>(() => {
  const el = root.value;
  if (el && el.clientWidth > 0 && el.clientHeight > 0) {
    return { width: el.clientWidth, height: el.clientHeight };
  }
  if (physicalWidth.value > 0 && physicalHeight.value > 0) {
    return {
      width: physicalWidth.value / scale.value,
      height: physicalHeight.value / scale.value,
    };
  }
  return {
    width: window.innerWidth || 1920,
    height: window.innerHeight || 1080,
  };
});

const hasSelection = computed(() => {
  if (!selection.value) return false;
  const real = toRealPixels(selection.value, scale.value);
  return real.width > 0 && real.height > 0;
});

const sameAreaDisabled = computed(() => shouldSkipForSameArea(mode.value, lastArea.value));

const selectionStyle = computed(() => {
  const r = selection.value;
  if (!r) return {};
  return {
    left: `${r.x}px`,
    top: `${r.y}px`,
    width: `${r.width}px`,
    height: `${r.height}px`,
  };
});

const hoveredWindowStyle = computed(() => {
  const w = hoveredWindow.value;
  if (!w) return {};
  return {
    left: `${w.rect.x}px`,
    top: `${w.rect.y}px`,
    width: `${w.rect.width}px`,
    height: `${w.rect.height}px`,
  };
});

const sizeBadgeText = computed(() => (selection.value ? formatRealSize(selection.value, scale.value) : ''));

const badgeStyle = computed(() => {
  const r = selection.value;
  if (!r) return {};
  const top = r.y >= 34 ? r.y - 30 : Math.min(logicalBounds.value.height - 28, r.y + r.height + 8);
  const left = Math.min(Math.max(8, r.x), Math.max(8, logicalBounds.value.width - 132));
  return { top: `${top}px`, left: `${left}px` };
});

const pointerReal = computed(() => ({
  x: Math.round(originX.value + pointerX.value * scale.value),
  y: Math.round(originY.value + pointerY.value * scale.value),
}));

const magnifierSample = computed(() => {
  const pixels = stillPixels.value;
  if (!pixels) return null;
  const bounds = logicalBounds.value;
  const px = bounds.width > 0 ? (pointerX.value / bounds.width) * pixels.width : 0;
  const py = bounds.height > 0 ? (pointerY.value / bounds.height) * pixels.height : 0;
  return sampleGrid(pixels.data, pixels.width, pixels.height, px, py, MAGNIFIER_GRID);
});

const magnifierStyle = computed(() => {
  const bounds = logicalBounds.value;
  const offset = 18;
  const boxW = 136;
  const boxH = 148;
  const left =
    pointerX.value + offset + boxW > bounds.width ? Math.max(8, pointerX.value - offset - boxW) : pointerX.value + offset;
  const top =
    pointerY.value + offset + boxH > bounds.height ? Math.max(8, pointerY.value - offset - boxH) : pointerY.value + offset;
  return { left: `${left}px`, top: `${top}px` };
});

function persist() {
  rememberOverlayState(
    {
      mode: mode.value,
      area: lastArea.value,
      delay: delay.value,
    },
    props.storage,
  );
}

function setMode(next: OverlayMode) {
  mode.value = resolveMode(next, 'area');
  if (mode.value !== 'window') hoveredWindow.value = null;
  persist();
}

function onDelayChange(e: Event) {
  const value = Number((e.target as HTMLSelectElement).value);
  if (!isOverlayDelay(value)) return;
  delay.value = value;
  persist();
}

function localPoint(e: PointerEvent): { x: number; y: number } {
  const rect = root.value?.getBoundingClientRect();
  return {
    x: rect ? e.clientX - rect.left : e.clientX,
    y: rect ? e.clientY - rect.top : e.clientY,
  };
}

function updatePointer(pt: { x: number; y: number }) {
  pointerX.value = pt.x;
  pointerY.value = pt.y;
  pointerVisible.value = true;
}

function clearGuides() {
  snappedX.value = null;
  snappedY.value = null;
}

function capturePointer(target: EventTarget | null, pointerId: number) {
  if (target instanceof HTMLElement && typeof target.setPointerCapture === 'function') {
    try {
      target.setPointerCapture(pointerId);
    } catch {
      // Synthetic pointer events in tests may not have an active pointer id.
    }
  }
}

function startDraw(e: PointerEvent) {
  if (e.button !== 0 || submitted.value) return;
  const pt = localPoint(e);
  updatePointer(pt);

  if (mode.value === 'window') {
    const target = hitWindow(props.windows, pt.x, pt.y);
    if (target) {
      hoveredWindow.value = target;
      selection.value = clampRect(target.rect, logicalBounds.value);
      void confirm();
    }
    return;
  }

  const start = snapPoint(pt.x, pt.y, props.windows, SNAP_DISTANCE, e.altKey);
  clearGuides();
  drag = { kind: 'draw', handle: null, startX: start.x, startY: start.y, originRect: null, pointerId: e.pointerId };
  selection.value = rectFromDrag(start.x, start.y, start.x, start.y, logicalBounds.value);
  capturePointer(root.value, e.pointerId);
}

function startMove(e: PointerEvent) {
  if (e.button !== 0 || !selection.value || submitted.value) return;
  e.stopPropagation();
  const pt = localPoint(e);
  updatePointer(pt);
  drag = {
    kind: 'move',
    handle: null,
    startX: pt.x,
    startY: pt.y,
    originRect: { ...selection.value },
    pointerId: e.pointerId,
  };
  capturePointer(root.value, e.pointerId);
}

function startResize(handle: Handle, e: PointerEvent) {
  if (e.button !== 0 || !selection.value || submitted.value) return;
  e.stopPropagation();
  const pt = localPoint(e);
  updatePointer(pt);
  drag = {
    kind: 'resize',
    handle,
    startX: pt.x,
    startY: pt.y,
    originRect: { ...selection.value },
    pointerId: e.pointerId,
  };
  capturePointer(root.value, e.pointerId);
}

function onPointerMove(e: PointerEvent) {
  const pt = localPoint(e);
  updatePointer(pt);

  if (!drag) {
    if (mode.value === 'window') {
      hoveredWindow.value = hitWindow(props.windows, pt.x, pt.y);
    } else if (hoveredWindow.value) {
      hoveredWindow.value = null;
    }
    return;
  }

  if (e.pointerId !== drag.pointerId) return;
  const bounds = logicalBounds.value;

  if (drag.kind === 'draw') {
    if (e.shiftKey) {
      clearGuides();
      selection.value = constrainSquare(drag.startX, drag.startY, pt.x, pt.y, bounds);
    } else {
      const snapped = snapPoint(pt.x, pt.y, props.windows, SNAP_DISTANCE, e.altKey);
      snappedX.value = !e.altKey && snapped.x !== pt.x ? snapped.x : null;
      snappedY.value = !e.altKey && snapped.y !== pt.y ? snapped.y : null;
      selection.value = rectFromDrag(drag.startX, drag.startY, snapped.x, snapped.y, bounds);
    }
  } else if (drag.kind === 'move' && drag.originRect) {
    const moved = moveRect(drag.originRect, pt.x - drag.startX, pt.y - drag.startY, bounds);
    const result = snapRect(moved, props.windows, bounds, SNAP_DISTANCE, e.altKey);
    selection.value = result.rect;
    snappedX.value = result.snappedX;
    snappedY.value = result.snappedY;
  } else if (drag.kind === 'resize' && drag.originRect && drag.handle) {
    clearGuides();
    selection.value = resizeRect(drag.originRect, drag.handle, pt.x - drag.startX, pt.y - drag.startY, bounds);
  }
}

function onPointerUp(e: PointerEvent) {
  if (!drag || e.pointerId !== drag.pointerId) return;
  drag = null;
  clearGuides();
  if (selection.value && (selection.value.width < 1 || selection.value.height < 1)) {
    selection.value = null;
  }
}

function onPointerLeave() {
  if (!drag) pointerVisible.value = false;
}

function onStillLoad() {
  const img = stillImg.value;
  if (!img || img.naturalWidth <= 0 || img.naturalHeight <= 0) return;
  try {
    const canvas = document.createElement('canvas');
    canvas.width = img.naturalWidth;
    canvas.height = img.naturalHeight;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;
    ctx.drawImage(img, 0, 0);
    const frame = ctx.getImageData(0, 0, canvas.width, canvas.height);
    stillPixels.value = { data: frame.data, width: frame.width, height: frame.height };
  } catch {
    stillPixels.value = null;
  }
}

function applySizeInput() {
  const parsed = parseExactSize(exactSizeText.value);
  if (!parsed) {
    sizeError.value = 'Use W × H';
    return;
  }
  sizeError.value = '';
  const bounds = logicalBounds.value;
  const base = selection.value ?? { x: 0, y: 0, width: 0, height: 0 };
  const cssW = parsed.width / scale.value;
  const cssH = parsed.height / scale.value;
  selection.value = applyExactSize(base, cssW, cssH, bounds);
}

function nudgeHandle(handle: Handle, e: KeyboardEvent) {
  if (!selection.value) return;
  const step = e.shiftKey ? 10 : 1;
  let dx = 0;
  let dy = 0;
  if (e.key === 'ArrowLeft') dx = -step;
  else if (e.key === 'ArrowRight') dx = step;
  else if (e.key === 'ArrowUp') dy = -step;
  else if (e.key === 'ArrowDown') dy = step;
  else return;
  e.preventDefault();
  e.stopPropagation();
  selection.value = resizeRect(selection.value, handle, dx, dy, logicalBounds.value);
}

function isFormTarget(target: EventTarget | null): boolean {
  return target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement || target instanceof HTMLSelectElement;
}

function isInteractiveTarget(target: EventTarget | null): boolean {
  return target instanceof HTMLButtonElement || isFormTarget(target);
}

async function cancel() {
  if (submitted.value) return;
  submitted.value = true;
  drag = null;
  clearGuides();
  await nativeOverlayDone({ token: token.value, cancel: true });
}

async function confirmRect(rect: Rect) {
  if (submitted.value) return;
  const real = toRealPixels(rect, scale.value, originX.value, originY.value);
  if (real.width === 0 || real.height === 0) return;
  submitted.value = true;
  drag = null;
  clearGuides();
  lastArea.value = { x: rect.x, y: rect.y, width: rect.width, height: rect.height };
  persist();
  await nativeOverlayDone({
    token: token.value,
    area: { x: real.x, y: real.y, w: real.width, h: real.height },
    cancel: false,
  });
}

async function confirm() {
  if (!selection.value || !hasSelection.value) return;
  await confirmRect(selection.value);
}

async function captureScreen() {
  const b = logicalBounds.value;
  if (b.width <= 0 || b.height <= 0) return;
  const full: Rect = { x: 0, y: 0, width: b.width, height: b.height };
  selection.value = full;
  await confirmRect(full);
}

async function captureSameArea() {
  if (sameAreaDisabled.value || !lastArea.value) return;
  const clamped = clampRect(lastArea.value, logicalBounds.value);
  selection.value = clamped;
  await confirmRect(clamped);
}

function onKeyDown(e: KeyboardEvent) {
  if (e.key === 'Escape') {
    e.preventDefault();
    void cancel();
    return;
  }

  if (isFormTarget(e.target)) return;

  if (e.key === 'Enter' && !(e.target instanceof HTMLButtonElement)) {
    e.preventDefault();
    void confirm();
    return;
  }

  if ((e.key === ' ' || e.code === 'Space') && !isInteractiveTarget(e.target)) {
    e.preventDefault();
    void captureScreen();
    return;
  }

  if (selection.value) {
    const nudged = nudgeRect(selection.value, e.key, e.shiftKey, logicalBounds.value);
    if (nudged) {
      e.preventDefault();
      selection.value = nudged;
    }
  }
}

function applyRefresh(payload: OverlayRefreshPayload) {
  token.value = payload.token;
  mode.value = resolveMode(payload.mode, mode.value);
  scale.value = payload.scale > 0 ? payload.scale : 1;
  originX.value = payload.originX;
  originY.value = payload.originY;
  physicalWidth.value = payload.width;
  physicalHeight.value = payload.height;
  selection.value = null;
  hoveredWindow.value = null;
  stillPixels.value = null;
  sizeError.value = '';
  submitted.value = false;
  drag = null;
  clearGuides();
  root.value?.focus();
}

onMounted(async () => {
  window.addEventListener('keydown', onKeyDown);
  root.value?.focus();
  if (native) {
    const { listen } = await import('@tauri-apps/api/event');
    stopListen = await listen<OverlayRefreshPayload>('capture-overlay-refresh', (event) => {
      applyRefresh(event.payload);
    });
  }
});

onBeforeUnmount(() => {
  window.removeEventListener('keydown', onKeyDown);
  stopListen?.();
});
</script>

<template>
  <div
    ref="root"
    class="overlay-root"
    role="application"
    tabindex="0"
    :data-mode="mode"
    aria-label="Screen area selection"
    @pointerdown="startDraw"
    @pointermove="onPointerMove"
    @pointerup="onPointerUp"
    @pointercancel="onPointerUp"
    @pointerleave="onPointerLeave"
  >
    <img v-if="stillSrc" ref="stillImg" class="overlay-still" :src="stillSrc" alt="" draggable="false" @load="onStillLoad" />
    <div v-if="!selection && !hoveredWindow" class="overlay-scrim" aria-hidden="true" />

    <div
      v-if="mode === 'window' && hoveredWindow && !selection"
      class="overlay-window-highlight"
      :style="hoveredWindowStyle"
      aria-hidden="true"
    >
      <span v-if="hoveredWindow.title" class="overlay-window-title">{{ hoveredWindow.title }}</span>
    </div>

    <div v-if="snappedX !== null" class="overlay-guide v" :style="{ left: `${snappedX}px` }" aria-hidden="true" />
    <div v-if="snappedY !== null" class="overlay-guide h" :style="{ top: `${snappedY}px` }" aria-hidden="true" />

    <div
      v-if="selection"
      class="overlay-selection"
      :style="selectionStyle"
      role="region"
      aria-label="Selected area"
      @pointerdown="startMove"
    >
      <button
        v-for="h in HANDLES"
        :key="h"
        type="button"
        class="overlay-handle"
        :class="`h-${h}`"
        :data-handle="h"
        :aria-label="handleLabels[h]"
        @pointerdown="startResize(h, $event)"
        @keydown="nudgeHandle(h, $event)"
      />
    </div>

    <div v-if="selection" class="overlay-size num" :style="badgeStyle" role="status" aria-live="polite">
      {{ sizeBadgeText }}<template v-if="rulerLabel"> · {{ rulerLabel }}</template>
    </div>

    <div v-if="pointerVisible" class="overlay-magnifier" :style="magnifierStyle" aria-hidden="true">
      <div v-if="magnifierSample" class="overlay-magnifier-grid">
        <span
          v-for="(hex, idx) in magnifierSample.cells"
          :key="idx"
          class="overlay-magnifier-cell"
          :style="{ backgroundColor: hex }"
        />
      </div>
      <div class="overlay-magnifier-meta num">
        <span>{{ pointerReal.x }}, {{ pointerReal.y }}</span>
        <span v-if="magnifierSample" class="overlay-magnifier-hex">
          <span class="overlay-magnifier-swatch" :style="{ backgroundColor: magnifierSample.centerHex }" />
          {{ magnifierSample.centerHex }}
        </span>
      </div>
    </div>

    <div class="overlay-hint" role="toolbar" aria-label="Area selection actions" @pointerdown.stop>
      <div class="overlay-modes" role="group" aria-label="Capture mode">
        <button
          v-for="item in modes"
          :key="item.id"
          type="button"
          class="overlay-mode-btn"
          :class="{ active: mode === item.id }"
          :data-mode-btn="item.id"
          :aria-pressed="mode === item.id"
          @click="setMode(item.id)"
        >
          {{ item.label }}
        </button>
      </div>

      <label class="overlay-size-form">
        <input
          v-model="exactSizeText"
          type="text"
          class="overlay-size-input num"
          placeholder="W × H"
          aria-label="Exact size"
          @keydown.enter.prevent.stop="applySizeInput"
        />
        <span v-if="sizeError" class="overlay-size-error" role="alert">{{ sizeError }}</span>
      </label>

      <select class="overlay-delay" :value="delay" aria-label="Capture delay" @change="onDelayChange">
        <option v-for="d in OVERLAY_DELAYS" :key="d" :value="d">{{ d }}s</option>
      </select>
      <template v-if="mode === 'colour'">
        <button
          type="button"
          class="overlay-mode-btn"
          :aria-label="`Colour format ${colourFormat.toUpperCase()}`"
          @click="cycleColourFormat"
        >
          {{ colourFormat.toUpperCase() }}
        </button>
        <button
          v-if="magnifierSample"
          type="button"
          class="overlay-mode-btn"
          aria-label="Copy colour"
          @click="copyMagnifierColour"
        >
          Copy {{ magnifierSample.centerHex }}
        </button>
      </template>

      <button type="button" class="overlay-btn" :disabled="sameAreaDisabled" @click="captureSameArea">Same area again</button>

      <button v-if="hasSelection" type="button" class="overlay-btn primary" @click="confirm">Capture</button>
      <button type="button" class="overlay-btn" @click="cancel">Cancel</button>
    </div>
  </div>
</template>

<style scoped>
.overlay-root {
  position: fixed;
  inset: 0;
  overflow: hidden;
  cursor: crosshair;
  user-select: none;
  touch-action: none;
  outline: none;
  background: var(--stage);
}

.overlay-still {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  object-fit: fill;
  pointer-events: none;
}

.overlay-scrim {
  position: absolute;
  inset: 0;
  background: rgb(15 20 18 / 0.35);
  pointer-events: none;
}

.overlay-window-highlight {
  position: absolute;
  border: 2px solid var(--qh-mint);
  background: rgb(42 157 123 / 0.12);
  box-shadow: 0 0 0 100vmax rgb(15 20 18 / 0.35);
  box-sizing: border-box;
  pointer-events: none;
}

.overlay-window-title {
  position: absolute;
  top: 6px;
  left: 6px;
  padding: 2px 6px;
  border-radius: var(--r-s);
  background: var(--panel);
  color: var(--ink);
  border: 1px solid var(--line);
  font-size: var(--text-s);
  font-weight: 600;
  white-space: nowrap;
}

.overlay-guide {
  position: absolute;
  background: var(--qh-mint);
  opacity: 0.85;
  pointer-events: none;
}

.overlay-guide.v {
  top: 0;
  bottom: 0;
  width: 1px;
}

.overlay-guide.h {
  left: 0;
  right: 0;
  height: 1px;
}

.overlay-selection {
  position: absolute;
  cursor: move;
  border: 2px solid var(--qh-mint);
  box-shadow: 0 0 0 100vmax rgb(15 20 18 / 0.45);
  box-sizing: border-box;
}

.overlay-handle {
  position: absolute;
  width: 12px;
  height: 12px;
  padding: 0;
  border-radius: 999px;
  border: 2px solid var(--on-action);
  background: var(--action);
  box-shadow: var(--shadow-1);
  transform: translate(-50%, -50%);
}

.overlay-handle:focus-visible {
  outline: 2px solid var(--focus);
  outline-offset: 2px;
}

.h-nw {
  top: 0;
  left: 0;
  cursor: nwse-resize;
}
.h-n {
  top: 0;
  left: 50%;
  cursor: ns-resize;
}
.h-ne {
  top: 0;
  left: 100%;
  cursor: nesw-resize;
}
.h-e {
  top: 50%;
  left: 100%;
  cursor: ew-resize;
}
.h-se {
  top: 100%;
  left: 100%;
  cursor: nwse-resize;
}
.h-s {
  top: 100%;
  left: 50%;
  cursor: ns-resize;
}
.h-sw {
  top: 100%;
  left: 0;
  cursor: nesw-resize;
}
.h-w {
  top: 50%;
  left: 0;
  cursor: ew-resize;
}

.overlay-size {
  position: absolute;
  padding: 3px 8px;
  border-radius: var(--r-s);
  background: var(--panel);
  color: var(--ink);
  border: 1px solid var(--line);
  font-size: var(--text-s);
  font-weight: 600;
  line-height: 1.3;
  box-shadow: var(--shadow-1);
  pointer-events: none;
  white-space: nowrap;
}

.overlay-magnifier {
  position: absolute;
  padding: 6px;
  border-radius: var(--r-s);
  background: var(--panel);
  color: var(--ink);
  border: 1px solid var(--line);
  box-shadow: var(--shadow-2);
  pointer-events: none;
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.overlay-magnifier-grid {
  display: grid;
  grid-template-columns: repeat(11, 8px);
  grid-template-rows: repeat(11, 8px);
  border: 1px solid var(--line-strong);
}

.overlay-magnifier-cell {
  width: 8px;
  height: 8px;
  box-sizing: border-box;
}

.overlay-magnifier-cell:nth-child(61) {
  outline: 1px solid var(--qh-mint);
  outline-offset: -1px;
}

.overlay-magnifier-meta {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
  font-size: 11px;
  line-height: 1.2;
  white-space: nowrap;
}

.overlay-magnifier-hex {
  display: inline-flex;
  align-items: center;
  gap: 4px;
}

.overlay-magnifier-swatch {
  display: inline-block;
  width: 9px;
  height: 9px;
  border-radius: 2px;
  border: 1px solid var(--line-strong);
}

.overlay-hint {
  position: fixed;
  left: 50%;
  bottom: var(--gap-4);
  transform: translateX(-50%);
  max-width: calc(100vw - 24px);
  display: flex;
  flex-wrap: nowrap;
  align-items: center;
  gap: var(--gap-2);
  padding: 6px var(--gap-3);
  border-radius: var(--r);
  background: var(--panel);
  color: var(--ink);
  border: 1px solid var(--line);
  box-shadow: var(--shadow-2);
  font-size: var(--text-s);
  cursor: default;
  overflow-x: auto;
}

.overlay-modes {
  display: inline-flex;
  align-items: center;
  gap: 2px;
}

.overlay-mode-btn {
  padding: 4px 8px;
  border-radius: var(--r-s);
  border: 1px solid transparent;
  background: transparent;
  color: var(--muted);
  font-size: var(--text-s);
  font-weight: 500;
  cursor: pointer;
  white-space: nowrap;
}

.overlay-mode-btn.active {
  background: var(--raised);
  border-color: var(--line-strong);
  color: var(--ink);
  font-weight: 600;
}

.overlay-size-form {
  display: inline-flex;
  align-items: center;
  gap: 4px;
}

.overlay-size-input {
  width: 82px;
  padding: 3px 6px;
  border-radius: var(--r-s);
  border: 1px solid var(--line-strong);
  background: var(--raised);
  color: var(--ink);
  font-size: var(--text-s);
}

.overlay-size-error {
  color: var(--muted);
  font-size: 11px;
  white-space: nowrap;
}

.overlay-delay {
  padding: 3px 6px;
  border-radius: var(--r-s);
  border: 1px solid var(--line-strong);
  background: var(--raised);
  color: var(--ink);
  font-size: var(--text-s);
}

.overlay-btn {
  padding: 4px 10px;
  border-radius: var(--r-s);
  border: 1px solid var(--line-strong);
  background: var(--raised);
  color: var(--ink);
  font-size: var(--text-s);
  font-weight: 600;
  cursor: pointer;
  white-space: nowrap;
}

.overlay-btn:disabled {
  opacity: 0.45;
  cursor: default;
}

.overlay-btn.primary {
  border-color: var(--action);
  background: var(--action);
  color: var(--on-action);
}

.overlay-mode-btn:focus-visible,
.overlay-size-input:focus-visible,
.overlay-delay:focus-visible,
.overlay-btn:focus-visible {
  outline: 2px solid var(--focus);
  outline-offset: 2px;
}
</style>
