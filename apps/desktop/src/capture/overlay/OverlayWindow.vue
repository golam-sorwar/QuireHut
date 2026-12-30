<script setup lang="ts">
/** Frozen screen overlay for choosing and adjusting a capture area in real pixels. */
import { computed, onBeforeUnmount, onMounted, ref } from 'vue';
import { native, nativeOverlayDone } from '@/lib/bridge';
import { mediaUrl } from '@/lib/clip';
import {
  HANDLES,
  formatRealSize,
  moveRect,
  rectFromDrag,
  resizeRect,
  toRealPixels,
  type Bounds,
  type Handle,
  type Rect,
} from './area';

interface OverlayRefreshPayload {
  token: string;
  mode: string;
  scale: number;
  originX: number;
  originY: number;
  width: number;
  height: number;
}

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
    mode: params.get('mode') ?? 'area',
    scale: scale > 0 ? scale : 1,
    originX: readNumber(params, 'originX', 0),
    originY: readNumber(params, 'originY', 0),
    width: readNumber(params, 'w', 0),
    height: readNumber(params, 'h', 0),
  };
}

const initial = readInitial();
const root = ref<HTMLElement | null>(null);
const token = ref(initial.token);
const mode = ref(initial.mode);
const scale = ref(initial.scale);
const originX = ref(initial.originX);
const originY = ref(initial.originY);
const physicalWidth = ref(initial.width);
const physicalHeight = ref(initial.height);

const selection = ref<Rect | null>(null);
const submitted = ref(false);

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

const sizeBadgeText = computed(() => (selection.value ? formatRealSize(selection.value, scale.value) : ''));

const badgeStyle = computed(() => {
  const r = selection.value;
  if (!r) return {};
  const top = r.y >= 34 ? r.y - 30 : Math.min(logicalBounds.value.height - 28, r.y + r.height + 8);
  const left = Math.min(Math.max(8, r.x), Math.max(8, logicalBounds.value.width - 132));
  return { top: `${top}px`, left: `${left}px` };
});

function localPoint(e: PointerEvent): { x: number; y: number } {
  const rect = root.value?.getBoundingClientRect();
  return {
    x: rect ? e.clientX - rect.left : e.clientX,
    y: rect ? e.clientY - rect.top : e.clientY,
  };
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
  drag = { kind: 'draw', handle: null, startX: pt.x, startY: pt.y, originRect: null, pointerId: e.pointerId };
  selection.value = rectFromDrag(pt.x, pt.y, pt.x, pt.y, logicalBounds.value);
  capturePointer(root.value, e.pointerId);
}

function startMove(e: PointerEvent) {
  if (e.button !== 0 || !selection.value || submitted.value) return;
  e.stopPropagation();
  const pt = localPoint(e);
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
  if (!drag || e.pointerId !== drag.pointerId) return;
  const pt = localPoint(e);
  const bounds = logicalBounds.value;
  if (drag.kind === 'draw') {
    selection.value = rectFromDrag(drag.startX, drag.startY, pt.x, pt.y, bounds);
  } else if (drag.kind === 'move' && drag.originRect) {
    selection.value = moveRect(drag.originRect, pt.x - drag.startX, pt.y - drag.startY, bounds);
  } else if (drag.kind === 'resize' && drag.originRect && drag.handle) {
    selection.value = resizeRect(drag.originRect, drag.handle, pt.x - drag.startX, pt.y - drag.startY, bounds);
  }
}

function onPointerUp(e: PointerEvent) {
  if (!drag || e.pointerId !== drag.pointerId) return;
  drag = null;
  if (selection.value && (selection.value.width < 1 || selection.value.height < 1)) {
    selection.value = null;
  }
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

async function cancel() {
  if (submitted.value) return;
  submitted.value = true;
  drag = null;
  await nativeOverlayDone({ token: token.value, cancel: true });
}

async function confirm() {
  if (submitted.value || !selection.value || !hasSelection.value) return;
  const real = toRealPixels(selection.value, scale.value, originX.value, originY.value);
  if (real.width === 0 || real.height === 0) return;
  submitted.value = true;
  drag = null;
  await nativeOverlayDone({
    token: token.value,
    area: { x: real.x, y: real.y, w: real.width, h: real.height },
    cancel: false,
  });
}

function onKeyDown(e: KeyboardEvent) {
  if (e.key === 'Escape') {
    e.preventDefault();
    void cancel();
  } else if (e.key === 'Enter' && !(e.target instanceof HTMLButtonElement)) {
    e.preventDefault();
    void confirm();
  }
}

function applyRefresh(payload: OverlayRefreshPayload) {
  token.value = payload.token;
  mode.value = payload.mode;
  scale.value = payload.scale > 0 ? payload.scale : 1;
  originX.value = payload.originX;
  originY.value = payload.originY;
  physicalWidth.value = payload.width;
  physicalHeight.value = payload.height;
  selection.value = null;
  submitted.value = false;
  drag = null;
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
  >
    <img v-if="stillSrc" class="overlay-still" :src="stillSrc" alt="" draggable="false" />
    <div v-if="!selection" class="overlay-scrim" aria-hidden="true" />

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
      {{ sizeBadgeText }}
    </div>

    <div class="overlay-hint" role="toolbar" aria-label="Area selection actions" @pointerdown.stop>
      <span class="hint-text">Drag to select · Enter to capture · Esc to cancel</span>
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

.overlay-hint {
  position: fixed;
  left: 50%;
  bottom: var(--gap-4);
  transform: translateX(-50%);
  display: flex;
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
}

.hint-text {
  color: var(--muted);
  white-space: nowrap;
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
}

.overlay-btn.primary {
  border-color: var(--action);
  background: var(--action);
  color: var(--on-action);
}

.overlay-btn:focus-visible {
  outline: 2px solid var(--focus);
  outline-offset: 2px;
}
</style>
