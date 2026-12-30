<script setup lang="ts">
/** Frameless always-on-top pinned picture window with drag, aspect-locked resize and click-through recovery. */
import { computed, onBeforeUnmount, onMounted, ref } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import { native, nativePinAct, type PinActAsk } from '@/lib/bridge';
import { mediaUrl } from '@/lib/clip';
import {
  arrowMove,
  clampOpacity,
  MAX_OPACITY,
  MIN_OPACITY,
  resizeKeepingAspect,
  stepOpacity,
  type PinStateSnapshot,
} from './pins';

export interface PinActionRequest extends PinActAsk {
  dx?: number;
  dy?: number;
  width?: number;
  opacity?: number;
  clickThrough?: boolean;
}

const props = defineProps<{
  token?: string;
  take?: string;
  width?: number;
  height?: number;
  aspect?: number;
  opacity?: number;
  clickThrough?: boolean;
  label?: string;
}>();

const emit = defineEmits<{ action: [request: PinActionRequest] }>();

function params(): URLSearchParams {
  if (typeof window === 'undefined') return new URLSearchParams();
  return new URLSearchParams(window.location.search);
}

function numericParam(query: URLSearchParams, key: string, fallback: number): number {
  const raw = Number(query.get(key));
  return Number.isFinite(raw) && raw > 0 ? raw : fallback;
}

const query = params();
const pinToken = ref(props.token ?? query.get('token') ?? '');
const pinTake = ref(props.take ?? query.get('take') ?? '');
const width = ref(props.width ?? numericParam(query, 'width', 360));
const height = ref(props.height ?? numericParam(query, 'height', 240));
const aspect = ref(
  props.aspect ?? (height.value > 0 && Number.isFinite(width.value / height.value) ? width.value / height.value : 1),
);
const rawOpacity = query.get('opacity');
const opacity = ref(clampOpacity(props.opacity ?? (rawOpacity !== null && rawOpacity !== '' ? Number(rawOpacity) : MAX_OPACITY)));
const clickThrough = ref(props.clickThrough ?? query.get('clickThrough') === '1');
const label = ref((props.label ?? query.get('label') ?? '').trim() || 'Pinned picture');
const copied = ref(false);

// Pins use the sharp full-resolution marked picture, never the 480 px library thumbnail.
const version = ref(0);
const failed = ref(false);
const previewSrc = computed(() =>
  pinTake.value && !failed.value ? mediaUrl(`take/${pinTake.value}/picture`) + (version.value ? `?v=${version.value}` : '') : '',
);
const opacityPercent = computed(() => `${Math.round(opacity.value * 100)}%`);
const accessibleLabel = computed(() => label.value || 'Pinned picture');

let stopListen: (() => void) | undefined;
let stopMarks: (() => void) | undefined;
let copiedTimer: ReturnType<typeof setTimeout> | undefined;
let resizeState: { startX: number; startWidth: number } | undefined;

async function sendAction(request: PinActionRequest) {
  emit('action', request);
  await nativePinAct(request);
}

function applySnapshot(next: PinStateSnapshot) {
  if (!next || (pinToken.value && next.token !== pinToken.value)) return;
  pinTake.value = next.take;
  width.value = next.width;
  height.value = next.height;
  aspect.value = next.aspect;
  opacity.value = clampOpacity(next.opacity);
  clickThrough.value = next.clickThrough;
  label.value = next.label || 'Pinned picture';
}

async function onOpacityInput(event: Event) {
  const input = event.target as HTMLInputElement;
  const next = clampOpacity(Number(input.value));
  opacity.value = next;
  await sendAction({ action: 'opacity', token: pinToken.value, opacity: next });
}

async function toggleClickThrough() {
  const next = !clickThrough.value;
  clickThrough.value = next;
  await sendAction({ action: 'click-through', token: pinToken.value, clickThrough: next });
}

async function copyPicture() {
  await sendAction({ action: 'copy', token: pinToken.value });
  copied.value = true;
  if (copiedTimer) clearTimeout(copiedTimer);
  copiedTimer = setTimeout(() => {
    copied.value = false;
  }, 1500);
}

async function closePin() {
  await sendAction({ action: 'close', token: pinToken.value });
}

async function onKeydown(event: KeyboardEvent) {
  if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'w') {
    event.preventDefault();
    await closePin();
    return;
  }
  const move = arrowMove(event.key, event.shiftKey);
  if (move) {
    event.preventDefault();
    await sendAction({ action: 'move', token: pinToken.value, dx: move.dx, dy: move.dy });
    return;
  }
  const nextOpacity = stepOpacity(opacity.value, event.key);
  if (nextOpacity !== null) {
    event.preventDefault();
    opacity.value = nextOpacity;
    await sendAction({ action: 'opacity', token: pinToken.value, opacity: nextOpacity });
  }
}

function startResize(event: PointerEvent) {
  event.preventDefault();
  event.stopPropagation();
  resizeState = { startX: event.clientX, startWidth: width.value };
  const handle = event.currentTarget as HTMLElement | null;
  handle?.setPointerCapture?.(event.pointerId);
}

async function moveResize(event: PointerEvent) {
  if (!resizeState) return;
  event.preventDefault();
  const next = resizeKeepingAspect(
    width.value,
    height.value,
    aspect.value,
    resizeState.startWidth + (event.clientX - resizeState.startX),
  );
  width.value = next.width;
  height.value = next.height;
  await sendAction({ action: 'resize', token: pinToken.value, width: next.width });
}

function endResize(event: PointerEvent) {
  if (!resizeState) return;
  resizeState = undefined;
  const handle = event.currentTarget as HTMLElement | null;
  handle?.releasePointerCapture?.(event.pointerId);
}

async function onResizeKeydown(event: KeyboardEvent) {
  const step = event.shiftKey ? 40 : 10;
  let delta = 0;
  if (event.key === 'ArrowRight' || event.key === 'ArrowDown') delta = step;
  else if (event.key === 'ArrowLeft' || event.key === 'ArrowUp') delta = -step;
  if (!delta) return;
  event.preventDefault();
  event.stopPropagation();
  const next = resizeKeepingAspect(width.value, height.value, aspect.value, width.value + delta);
  width.value = next.width;
  height.value = next.height;
  await sendAction({ action: 'resize', token: pinToken.value, width: next.width });
}

onMounted(async () => {
  if (!native) return;
  const { listen } = await import('@tauri-apps/api/event');
  stopListen = await listen<PinStateSnapshot>('pin-state', (event) => applySnapshot(event.payload));
  stopMarks = await listen<string>('capture-marks', (event) => {
    if (event.payload !== pinTake.value) return;
    failed.value = false;
    version.value++;
  });
});

onBeforeUnmount(() => {
  stopListen?.();
  stopMarks?.();
  if (copiedTimer) clearTimeout(copiedTimer);
});
</script>

<template>
  <main
    class="pin-window"
    :class="{ 'is-click-through': clickThrough }"
    role="region"
    tabindex="0"
    :aria-label="accessibleLabel"
    @keydown="onKeydown"
  >
    <div class="pin-stage" data-tauri-drag-region>
      <img
        v-if="previewSrc"
        :key="previewSrc"
        class="pin-image"
        data-tauri-drag-region
        :src="previewSrc"
        :alt="accessibleLabel"
        :style="{ opacity: String(opacity) }"
        draggable="false"
        @error="failed = true"
      />
      <div v-else class="pin-empty" data-tauri-drag-region>
        <AppIcon name="pin" :size="20" />
        <span>No picture</span>
      </div>
    </div>

    <div v-if="clickThrough" class="pin-notice" role="status" aria-live="polite">
      Clicks pass through — restore clicks from the menu or tray
    </div>

    <div class="pin-bar" role="toolbar" aria-label="Pinned picture controls">
      <label class="opacity-control" title="Opacity">
        <span class="sr-only">Opacity</span>
        <input
          type="range"
          :min="MIN_OPACITY"
          :max="MAX_OPACITY"
          step="0.05"
          :value="opacity"
          aria-label="Opacity"
          @input="onOpacityInput"
        />
        <span class="opacity-value num" aria-hidden="true">{{ opacityPercent }}</span>
      </label>

      <div class="bar-actions">
        <button
          type="button"
          class="pin-btn"
          :class="{ active: clickThrough }"
          :aria-pressed="clickThrough"
          aria-label="Click through"
          :title="clickThrough ? 'Restore clicks' : 'Let clicks pass through'"
          @click="toggleClickThrough"
        >
          <AppIcon :name="clickThrough ? 'hand' : 'cursor'" :size="14" />
        </button>
        <button
          type="button"
          class="pin-btn"
          :class="{ active: copied }"
          aria-label="Copy picture"
          :title="copied ? 'Copied' : 'Copy picture'"
          @click="copyPicture"
        >
          <AppIcon name="copy" :size="14" />
        </button>
        <button
          type="button"
          class="pin-btn danger"
          aria-label="Close pinned picture"
          title="Close pinned picture"
          @click="closePin"
        >
          <AppIcon name="close" :size="14" />
        </button>
      </div>
    </div>

    <button
      type="button"
      class="resize-handle"
      aria-label="Resize pinned picture"
      title="Drag or use arrow keys to resize"
      @pointerdown="startResize"
      @pointermove="moveResize"
      @pointerup="endResize"
      @pointercancel="endResize"
      @keydown="onResizeKeydown"
    >
      <AppIcon name="resize" :size="12" />
    </button>
  </main>
</template>

<style scoped>
.pin-window {
  position: relative;
  width: 100%;
  height: 100%;
  overflow: hidden;
  background: var(--panel);
  color: var(--ink);
  font-family: var(--font);
  border: 1px solid var(--line-strong);
  border-radius: var(--r-s);
  box-shadow: var(--shadow-2);
  user-select: none;
  outline: none;
}

.pin-window:focus-visible {
  border-color: var(--focus);
  box-shadow: 0 0 0 2px var(--focus);
}

.pin-stage {
  width: 100%;
  height: 100%;
  display: grid;
  place-items: center;
  cursor: grab;
  overflow: hidden;
}

.pin-stage:active {
  cursor: grabbing;
}

.pin-image {
  width: 100%;
  height: 100%;
  object-fit: contain;
  display: block;
  transition: opacity var(--fast) var(--ease);
}

.pin-empty {
  display: flex;
  align-items: center;
  gap: var(--gap-2);
  color: var(--muted);
  font-size: var(--text-s);
}

.pin-notice {
  position: absolute;
  left: 6px;
  right: 6px;
  top: 6px;
  padding: 4px 8px;
  border-radius: var(--r-s);
  border: 1px solid var(--line-strong);
  background: var(--raised);
  color: var(--ink);
  font-size: 11px;
  line-height: 1.3;
  text-align: center;
  box-shadow: var(--shadow-1);
  pointer-events: none;
}

.pin-bar {
  position: absolute;
  left: 6px;
  right: 28px;
  bottom: 6px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--gap-2);
  padding: 4px 6px;
  border-radius: var(--r-s);
  border: 1px solid var(--line-strong);
  background: var(--raised);
  color: var(--ink);
  box-shadow: var(--shadow-2);
  opacity: 0;
  transform: translateY(4px);
  transition:
    opacity var(--fast) var(--ease),
    transform var(--fast) var(--ease);
}

.pin-window:hover .pin-bar,
.pin-window:focus-within .pin-bar,
.pin-window.is-click-through .pin-bar {
  opacity: 1;
  transform: translateY(0);
}

.opacity-control {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
  flex: 1 1 auto;
}

.opacity-control input[type='range'] {
  width: 100%;
  max-width: 96px;
  accent-color: var(--action);
  cursor: pointer;
}

.opacity-value {
  font-size: 11px;
  color: var(--muted);
  min-width: 30px;
  text-align: right;
}

.bar-actions {
  display: flex;
  align-items: center;
  gap: 2px;
  flex: 0 0 auto;
}

.pin-btn {
  display: grid;
  place-items: center;
  width: 24px;
  height: 24px;
  padding: 0;
  border: 1px solid transparent;
  border-radius: var(--r-s);
  background: transparent;
  color: var(--ink);
  cursor: pointer;
}

.pin-btn:hover {
  background: var(--tint);
  color: var(--tint-ink);
}

.pin-btn.active {
  background: var(--tint);
  border-color: var(--line-strong);
  color: var(--tint-ink);
}

.pin-btn.danger:hover {
  background: var(--danger-tint);
  color: var(--danger);
}

.pin-btn:focus-visible,
.resize-handle:focus-visible,
.opacity-control input[type='range']:focus-visible {
  outline: 2px solid var(--focus);
  outline-offset: 1px;
}

.resize-handle {
  position: absolute;
  right: 4px;
  bottom: 4px;
  width: 20px;
  height: 20px;
  padding: 0;
  display: grid;
  place-items: center;
  border: 1px solid var(--line-strong);
  border-radius: var(--r-s);
  background: var(--raised);
  color: var(--muted);
  cursor: nwse-resize;
  opacity: 0;
  transition: opacity var(--fast) var(--ease);
}

.pin-window:hover .resize-handle,
.pin-window:focus-within .resize-handle {
  opacity: 1;
}

.resize-handle:hover {
  color: var(--ink);
  background: var(--tint);
}

.sr-only {
  position: absolute;
  width: 1px;
  height: 1px;
  padding: 0;
  margin: -1px;
  overflow: hidden;
  clip: rect(0, 0, 0, 0);
  white-space: nowrap;
  border: 0;
}
</style>
