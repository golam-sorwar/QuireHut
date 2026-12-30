<script setup lang="ts">
/** Transparent annotation overlay for drawing on screen while recording. */
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import {
  DEFAULT_STROKE_WIDTH,
  DRAW_COLOURS,
  addStroke,
  arrowHeadPoints,
  boxGeometry,
  clearStrokes,
  createDrawState,
  drawAvailable,
  enterDrawMode,
  leaveDrawMode,
  strokePath,
  undoStroke,
  type DrawPoint,
  type DrawStroke,
  type DrawTool,
} from './draw';

const props = withDefaults(
  defineProps<{
    active?: boolean;
    available?: boolean;
    unavailableReason?: string;
    initialStrokes?: DrawStroke[];
  }>(),
  {
    active: false,
    available: true,
    unavailableReason: '',
    initialStrokes: () => [],
  },
);

const emit = defineEmits<{
  exit: [];
  'update:strokes': [strokes: DrawStroke[]];
}>();

const TOOL_OPTIONS: readonly { id: DrawTool; label: string }[] = [
  { id: 'pen', label: 'Pen' },
  { id: 'arrow', label: 'Arrow' },
  { id: 'box', label: 'Box' },
];

const COLOUR_LABELS: Record<(typeof DRAW_COLOURS)[number], string> = {
  '#ef4444': 'Red',
  '#2563eb': 'Blue',
};

const state = ref(
  createDrawState({
    active: props.available && props.active,
    strokes: props.initialStrokes,
  }),
);
const draft = ref<DrawStroke | null>(null);
const surfaceEl = ref<SVGSVGElement | null>(null);

let strokeSequence = 0;
let activePointerId: number | null = null;
const handledEscapeEvents = new WeakSet<Event>();

const fallbackReason = computed(() => drawAvailable({ clickThroughSupported: false }).reason);
const reasonText = computed(() => props.unavailableReason.trim() || fallbackReason.value);
const isDrawingActive = computed(() => props.available && state.value.active);
const surfacePointerEvents = computed(() => (isDrawingActive.value ? 'auto' : 'none'));
const displayedStrokes = computed(() => (draft.value ? [...state.value.strokes, draft.value] : state.value.strokes));
const hasStrokes = computed(() => state.value.strokes.length > 0);

watch(
  () => props.active,
  (nextActive) => {
    if (!props.available) {
      draft.value = null;
      state.value = leaveDrawMode(state.value);
      return;
    }
    if (nextActive) {
      state.value = enterDrawMode(state.value);
    } else {
      draft.value = null;
      state.value = leaveDrawMode(state.value);
    }
  },
);

watch(
  () => props.available,
  (nextAvailable) => {
    if (!nextAvailable) {
      draft.value = null;
      state.value = leaveDrawMode(state.value);
    }
  },
);

watch(
  () => props.initialStrokes,
  (nextStrokes) => {
    state.value = createDrawState({
      active: state.value.active && props.available,
      tool: state.value.tool,
      colour: state.value.colour,
      strokes: nextStrokes,
    });
  },
);

function selectTool(tool: DrawTool) {
  state.value = { ...state.value, tool };
}

function selectColour(colour: string) {
  state.value = { ...state.value, colour };
}

function exitDrawing() {
  draft.value = null;
  activePointerId = null;
  state.value = leaveDrawMode(state.value);
  emit('exit');
}

function handleUndo() {
  state.value = undoStroke(state.value);
  emit('update:strokes', state.value.strokes);
}

function handleClear() {
  draft.value = null;
  state.value = clearStrokes(state.value);
  emit('update:strokes', state.value.strokes);
}

function pointFromEvent(event: PointerEvent): DrawPoint {
  const el = surfaceEl.value;
  if (!el) return { x: event.clientX, y: event.clientY };
  const rect = el.getBoundingClientRect();
  return {
    x: event.clientX - rect.left,
    y: event.clientY - rect.top,
  };
}

function nextStrokeId(): string {
  strokeSequence += 1;
  return `stroke-${strokeSequence}`;
}

function onPointerDown(event: PointerEvent) {
  if (!isDrawingActive.value || event.button !== 0) return;
  event.preventDefault();
  const start = pointFromEvent(event);
  activePointerId = event.pointerId;
  draft.value = {
    id: nextStrokeId(),
    tool: state.value.tool,
    colour: state.value.colour,
    width: DEFAULT_STROKE_WIDTH,
    points: [start],
  };
  const target = event.currentTarget as Element | null;
  if (target && typeof target.setPointerCapture === 'function') {
    try {
      target.setPointerCapture(event.pointerId);
    } catch {
      // Synthetic pointer events in tests may not support capture.
    }
  }
}

function onPointerMove(event: PointerEvent) {
  if (!isDrawingActive.value || !draft.value || activePointerId !== event.pointerId) return;
  const point = pointFromEvent(event);
  const current = draft.value;
  if (current.tool === 'pen') {
    draft.value = { ...current, points: [...current.points, point] };
  } else {
    const start = current.points[0] ?? point;
    draft.value = { ...current, points: [start, point] };
  }
}

function onPointerUp(event: PointerEvent) {
  if (!draft.value || activePointerId !== event.pointerId) return;
  const finished = draft.value;
  draft.value = null;
  activePointerId = null;
  const point = pointFromEvent(event);
  const points =
    finished.tool === 'pen' ? (finished.points.length > 0 ? finished.points : [point]) : [finished.points[0] ?? point, point];
  if (finished.tool !== 'pen') {
    const first = points[0];
    const last = points[1];
    if (!first || !last || (first.x === last.x && first.y === last.y)) return;
  }
  state.value = addStroke(state.value, { ...finished, points });
  emit('update:strokes', state.value.strokes);
}

function onPointerCancel() {
  draft.value = null;
  activePointerId = null;
}

function onKeydown(event: KeyboardEvent) {
  if (event.key !== 'Escape' || handledEscapeEvents.has(event)) return;
  handledEscapeEvents.add(event);
  event.preventDefault();
  exitDrawing();
}

function boxAttrs(stroke: DrawStroke) {
  const start = stroke.points[0] ?? { x: 0, y: 0 };
  const end = stroke.points[stroke.points.length - 1] ?? start;
  return boxGeometry(start, end);
}

function arrowEndpoints(stroke: DrawStroke) {
  const start = stroke.points[0] ?? { x: 0, y: 0 };
  const end = stroke.points[stroke.points.length - 1] ?? start;
  return { start, end, head: arrowHeadPoints(start, end) };
}

function penSinglePoint(stroke: DrawStroke): DrawPoint | null {
  return stroke.points.length === 1 ? (stroke.points[0] ?? null) : null;
}

onMounted(() => {
  window.addEventListener('keydown', onKeydown);
});

onBeforeUnmount(() => {
  window.removeEventListener('keydown', onKeydown);
});
</script>

<template>
  <div class="draw-overlay" :class="{ 'is-active': isDrawingActive }" @keydown="onKeydown">
    <div v-if="!available" class="draw-unavailable" role="status" aria-live="polite">
      {{ reasonText }}
    </div>

    <template v-else>
      <svg
        ref="surfaceEl"
        class="draw-surface"
        :class="{ 'is-active': isDrawingActive }"
        :style="{ pointerEvents: surfacePointerEvents }"
        :aria-hidden="!isDrawingActive"
        aria-label="Recording annotation canvas"
        @pointerdown="onPointerDown"
        @pointermove="onPointerMove"
        @pointerup="onPointerUp"
        @pointercancel="onPointerCancel"
      >
        <g v-for="stroke in displayedStrokes" :key="stroke.id" class="draw-stroke" :data-tool="stroke.tool">
          <template v-if="stroke.tool === 'pen'">
            <circle
              v-if="penSinglePoint(stroke)"
              :cx="penSinglePoint(stroke)?.x"
              :cy="penSinglePoint(stroke)?.y"
              :r="stroke.width / 2"
              :fill="stroke.colour"
            />
            <path
              v-else
              :d="strokePath(stroke.points)"
              fill="none"
              :stroke="stroke.colour"
              :stroke-width="stroke.width"
              stroke-linecap="round"
              stroke-linejoin="round"
            />
          </template>
          <template v-else-if="stroke.tool === 'arrow'">
            <line
              :x1="arrowEndpoints(stroke).start.x"
              :y1="arrowEndpoints(stroke).start.y"
              :x2="arrowEndpoints(stroke).end.x"
              :y2="arrowEndpoints(stroke).end.y"
              :stroke="stroke.colour"
              :stroke-width="stroke.width"
              stroke-linecap="round"
            />
            <polyline
              v-if="arrowEndpoints(stroke).head"
              :points="arrowEndpoints(stroke).head"
              fill="none"
              :stroke="stroke.colour"
              :stroke-width="stroke.width"
              stroke-linecap="round"
              stroke-linejoin="round"
            />
          </template>
          <rect
            v-else
            :x="boxAttrs(stroke).x"
            :y="boxAttrs(stroke).y"
            :width="boxAttrs(stroke).width"
            :height="boxAttrs(stroke).height"
            fill="none"
            :stroke="stroke.colour"
            :stroke-width="stroke.width"
            stroke-linejoin="round"
          />
        </g>
      </svg>

      <div v-if="isDrawingActive" class="draw-bar" role="toolbar" aria-label="Drawing controls">
        <div class="draw-group" role="group" aria-label="Drawing tools">
          <button
            v-for="tool in TOOL_OPTIONS"
            :key="tool.id"
            type="button"
            class="draw-btn"
            :class="{ 'is-selected': state.tool === tool.id }"
            :aria-pressed="state.tool === tool.id"
            :aria-label="tool.label"
            @click="selectTool(tool.id)"
          >
            {{ tool.label }}
          </button>
        </div>

        <span class="draw-divider" aria-hidden="true" />

        <div class="draw-group" role="group" aria-label="Drawing colours">
          <button
            v-for="colour in DRAW_COLOURS"
            :key="colour"
            type="button"
            class="draw-colour"
            :class="{ 'is-selected': state.colour === colour }"
            :style="{ backgroundColor: colour }"
            :data-colour="colour"
            :aria-label="`${COLOUR_LABELS[colour]} ink`"
            :aria-pressed="state.colour === colour"
            @click="selectColour(colour)"
          />
        </div>

        <span class="draw-divider" aria-hidden="true" />

        <div class="draw-group" role="group" aria-label="Canvas actions">
          <button type="button" class="draw-btn" aria-label="Undo" :disabled="!hasStrokes" @click="handleUndo">Undo</button>
          <button type="button" class="draw-btn" aria-label="Clear" :disabled="!hasStrokes" @click="handleClear">Clear</button>
          <button type="button" class="draw-btn draw-exit" aria-label="Exit drawing" @click="exitDrawing">Exit</button>
        </div>
      </div>
    </template>
  </div>
</template>

<style scoped>
.draw-overlay {
  position: fixed;
  inset: 0;
  background: transparent;
  pointer-events: none;
  font-family: var(--font);
  color: var(--ink);
}

.draw-surface {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  pointer-events: none;
  touch-action: none;
}

.draw-surface.is-active {
  pointer-events: auto;
  cursor: crosshair;
}

.draw-bar {
  position: fixed;
  bottom: var(--gap-4);
  left: 50%;
  transform: translateX(-50%);
  display: inline-flex;
  align-items: center;
  gap: var(--gap-2);
  padding: var(--gap-2) var(--gap-3);
  max-width: calc(100vw - var(--gap-5));
  flex-wrap: wrap;
  justify-content: center;
  background: var(--raised);
  border: 1px solid var(--line);
  border-radius: var(--r-l);
  box-shadow: var(--shadow-2);
  pointer-events: auto;
}

.draw-group {
  display: inline-flex;
  align-items: center;
  gap: var(--gap-1);
}

.draw-divider {
  width: 1px;
  height: 20px;
  background: var(--line);
}

.draw-btn {
  appearance: none;
  border: 1px solid transparent;
  border-radius: var(--r-s);
  background: transparent;
  color: var(--ink);
  font-family: var(--font);
  font-size: var(--text);
  font-weight: 500;
  line-height: 1;
  padding: 6px 10px;
  cursor: pointer;
  transition:
    background var(--fast) var(--ease),
    border-color var(--fast) var(--ease);
}

.draw-btn:hover:not(:disabled) {
  background: var(--sunken);
}

.draw-btn:focus-visible,
.draw-colour:focus-visible {
  outline: 2px solid var(--focus);
  outline-offset: 2px;
}

.draw-btn.is-selected {
  background: var(--tint);
  border-color: var(--action);
  color: var(--tint-ink);
}

.draw-btn:disabled {
  color: var(--faint);
  opacity: 0.6;
  cursor: default;
}

.draw-exit {
  background: var(--action);
  color: var(--on-action);
}

.draw-exit:hover:not(:disabled) {
  background: var(--action-hover);
}

.draw-colour {
  width: 24px;
  height: 24px;
  padding: 0;
  border-radius: 999px;
  border: 2px solid var(--panel);
  box-shadow: 0 0 0 1px var(--line-strong);
  cursor: pointer;
}

.draw-colour.is-selected {
  box-shadow: 0 0 0 2px var(--focus);
}

.draw-unavailable {
  position: fixed;
  bottom: var(--gap-4);
  left: 50%;
  transform: translateX(-50%);
  max-width: min(520px, calc(100vw - var(--gap-5)));
  padding: var(--gap-2) var(--gap-3);
  border: 1px solid var(--line);
  border-radius: var(--r);
  background: var(--warn-tint);
  color: var(--warn);
  font-size: var(--text-s);
  line-height: 1.4;
  pointer-events: auto;
  box-shadow: var(--shadow-1);
}
</style>
