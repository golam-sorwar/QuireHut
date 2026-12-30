<script setup lang="ts">
/** Floating speaker notes window for reading Notes & Reminders text while recording. */
import { computed, onBeforeUnmount, ref, watch } from 'vue';
import {
  DEFAULT_NOTES_FONT_SIZE,
  MAX_NOTES_FONT_SIZE,
  MAX_NOTES_SCROLL_SPEED,
  MIN_NOTES_FONT_SIZE,
  MIN_NOTES_SCROLL_SPEED,
  clampNotesFontSize,
  clampNotesScrollSpeed,
  notesExclusionNotice,
} from '../draw/draw';

const DEFAULT_AUTO_SCROLL_SPEED = 24;
const FONT_STEP = 2;

const props = withDefaults(
  defineProps<{
    title?: string;
    text: string;
    canExcludeFromCapture?: boolean;
    fontSize?: number;
    scrollSpeed?: number;
  }>(),
  {
    title: 'Speaker notes',
    canExcludeFromCapture: false,
    fontSize: DEFAULT_NOTES_FONT_SIZE,
    scrollSpeed: 0,
  },
);

const emit = defineEmits<{
  'update:fontSize': [size: number];
  'update:scrollSpeed': [speed: number];
  close: [];
}>();

const currentFontSize = ref(clampNotesFontSize(props.fontSize));
const currentScrollSpeed = ref(clampNotesScrollSpeed(props.scrollSpeed));
const autoScrolling = ref(false);
const bodyEl = ref<HTMLElement | null>(null);

let frameId: number | null = null;
let lastFrameTime = 0;

const noteTitle = computed(() => props.title.trim() || 'Speaker notes');
const exclusionNotice = computed(() => notesExclusionNotice(props.canExcludeFromCapture));
const canShrinkFont = computed(() => currentFontSize.value > MIN_NOTES_FONT_SIZE);
const canGrowFont = computed(() => currentFontSize.value < MAX_NOTES_FONT_SIZE);

watch(
  () => props.fontSize,
  (next) => {
    currentFontSize.value = clampNotesFontSize(next);
  },
);

watch(
  () => props.scrollSpeed,
  (next) => {
    const clamped = clampNotesScrollSpeed(next);
    currentScrollSpeed.value = clamped;
    if (clamped === 0) stopScrollLoop();
  },
);

function stopScrollLoop() {
  autoScrolling.value = false;
  lastFrameTime = 0;
  if (frameId !== null && typeof cancelAnimationFrame === 'function') {
    cancelAnimationFrame(frameId);
  }
  frameId = null;
}

function stepScroll(timestamp: number) {
  if (!autoScrolling.value) return;
  const el = bodyEl.value;
  if (lastFrameTime > 0 && el && currentScrollSpeed.value > 0) {
    const dt = Math.min(100, Math.max(0, timestamp - lastFrameTime));
    el.scrollTop += (currentScrollSpeed.value * dt) / 1000;
  }
  lastFrameTime = timestamp;
  if (typeof requestAnimationFrame === 'function') {
    frameId = requestAnimationFrame(stepScroll);
  }
}

function startScrollLoop() {
  if (currentScrollSpeed.value === 0) {
    currentScrollSpeed.value = DEFAULT_AUTO_SCROLL_SPEED;
    emit('update:scrollSpeed', DEFAULT_AUTO_SCROLL_SPEED);
  }
  if (autoScrolling.value) return;
  autoScrolling.value = true;
  lastFrameTime = 0;
  if (typeof requestAnimationFrame === 'function') {
    frameId = requestAnimationFrame(stepScroll);
  }
}

function toggleAutoScroll() {
  if (autoScrolling.value) {
    stopScrollLoop();
  } else {
    startScrollLoop();
  }
}

function updateFontSize(raw: number) {
  const next = clampNotesFontSize(raw);
  currentFontSize.value = next;
  emit('update:fontSize', next);
}

function onFontSliderInput(event: Event) {
  const input = event.target as HTMLInputElement;
  updateFontSize(Number(input.value));
}

function updateScrollSpeed(raw: number) {
  const next = clampNotesScrollSpeed(raw);
  currentScrollSpeed.value = next;
  if (next === 0) stopScrollLoop();
  emit('update:scrollSpeed', next);
}

function onSpeedInput(event: Event) {
  const input = event.target as HTMLInputElement;
  updateScrollSpeed(Number(input.value));
}

function handleClose() {
  stopScrollLoop();
  emit('close');
}

onBeforeUnmount(() => {
  stopScrollLoop();
});
</script>

<template>
  <section class="notes-window" role="region" :aria-label="noteTitle">
    <header class="notes-header">
      <h2 class="notes-title">{{ noteTitle }}</h2>
      <button type="button" class="notes-close" aria-label="Close speaker notes" @click="handleClose">Close</button>
    </header>

    <div v-if="exclusionNotice" class="notes-warning" role="alert">
      {{ exclusionNotice }}
    </div>

    <div class="notes-controls" role="toolbar" aria-label="Speaker notes controls">
      <div class="control-group" role="group" aria-label="Font size">
        <span class="control-label">Text</span>
        <button
          type="button"
          class="notes-btn"
          aria-label="Decrease font size"
          :disabled="!canShrinkFont"
          @click="updateFontSize(currentFontSize - FONT_STEP)"
        >
          -
        </button>
        <input
          type="range"
          class="notes-range"
          aria-label="Font size"
          :min="MIN_NOTES_FONT_SIZE"
          :max="MAX_NOTES_FONT_SIZE"
          :value="currentFontSize"
          @input="onFontSliderInput"
        />
        <button
          type="button"
          class="notes-btn"
          aria-label="Increase font size"
          :disabled="!canGrowFont"
          @click="updateFontSize(currentFontSize + FONT_STEP)"
        >
          +
        </button>
        <span class="control-value" data-testid="font-size-value">{{ currentFontSize }} px</span>
      </div>

      <div class="control-group" role="group" aria-label="Auto-scroll">
        <button
          type="button"
          class="notes-btn notes-toggle"
          :class="{ 'is-active': autoScrolling }"
          :aria-pressed="autoScrolling"
          aria-label="Toggle auto-scroll"
          @click="toggleAutoScroll"
        >
          {{ autoScrolling ? 'Pause scroll' : 'Auto-scroll' }}
        </button>
        <input
          type="range"
          class="notes-range"
          aria-label="Scroll speed"
          :min="MIN_NOTES_SCROLL_SPEED"
          :max="MAX_NOTES_SCROLL_SPEED"
          :value="currentScrollSpeed"
          @input="onSpeedInput"
        />
        <span class="control-value" data-testid="scroll-speed-value">{{ currentScrollSpeed }} px/s</span>
      </div>
    </div>

    <article ref="bodyEl" class="notes-body" :style="{ fontSize: `${currentFontSize}px` }">
      {{ text }}
    </article>
  </section>
</template>

<style scoped>
.notes-window {
  display: flex;
  flex-direction: column;
  height: 100%;
  min-height: 220px;
  max-height: 100vh;
  background: var(--panel);
  color: var(--ink);
  border: 1px solid var(--line);
  border-radius: var(--r-l);
  box-shadow: var(--shadow-2);
  font-family: var(--font);
  overflow: hidden;
}

.notes-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--gap-2);
  padding: var(--gap-2) var(--gap-3);
  border-bottom: 1px solid var(--line);
  background: var(--raised);
}

.notes-title {
  margin: 0;
  font-size: var(--text-m);
  font-weight: 600;
  line-height: 1.3;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.notes-warning {
  padding: var(--gap-2) var(--gap-3);
  background: var(--warn-tint);
  color: var(--warn);
  border-bottom: 1px solid var(--line);
  font-size: var(--text-s);
  line-height: 1.4;
}

.notes-controls {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--gap-2) var(--gap-3);
  padding: var(--gap-2) var(--gap-3);
  background: var(--sunken);
  border-bottom: 1px solid var(--line);
}

.control-group {
  display: inline-flex;
  align-items: center;
  gap: var(--gap-1);
}

.control-label,
.control-value {
  font-size: var(--text-s);
  color: var(--muted);
  white-space: nowrap;
}

.control-value {
  min-width: 44px;
  font-variant-numeric: tabular-nums;
}

.notes-range {
  width: 84px;
  accent-color: var(--action);
}

.notes-btn,
.notes-close {
  appearance: none;
  border: 1px solid var(--line);
  border-radius: var(--r-s);
  background: var(--raised);
  color: var(--ink);
  font-family: var(--font);
  font-size: var(--text-s);
  font-weight: 500;
  line-height: 1;
  padding: 5px 8px;
  cursor: pointer;
  transition:
    background var(--fast) var(--ease),
    border-color var(--fast) var(--ease);
}

.notes-btn:hover:not(:disabled),
.notes-close:hover {
  background: var(--canvas);
  border-color: var(--line-strong);
}

.notes-btn:disabled {
  color: var(--faint);
  opacity: 0.6;
  cursor: default;
}

.notes-toggle.is-active {
  background: var(--tint);
  border-color: var(--action);
  color: var(--tint-ink);
}

.notes-btn:focus-visible,
.notes-close:focus-visible,
.notes-range:focus-visible {
  outline: 2px solid var(--focus);
  outline-offset: 2px;
}

.notes-body {
  flex: 1;
  overflow-y: auto;
  padding: var(--gap-4);
  line-height: 1.55;
  white-space: pre-wrap;
  overflow-wrap: break-word;
}
</style>
