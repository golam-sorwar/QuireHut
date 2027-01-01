<script setup lang="ts">
/** Shared SVG drawing and selection layer laid over a picture. */
import { computed, ref } from 'vue';
import type { Point } from '@/bindings/Point';
import {
  DEFAULT_LABEL_SIZE,
  DEFAULT_MARK_COLOUR,
  DEFAULT_MARK_WIDTH,
  clampArea,
  isFillableKind,
  isShapeTool,
  type MarkHide,
  type MarkHideArea,
  type MarkLabel,
  type MarkSelection,
  type MarkShape,
  type MarkShapeTool,
  type MarkTool,
} from './marks';

const props = withDefaults(
  defineProps<{
    shapes: MarkShape[];
    labels: MarkLabel[];
    hide: MarkHide;
    tool: MarkTool;
    colour?: string;
    width?: number;
    fill?: boolean;
    opacity?: number;
    disabled?: boolean;
    selected?: MarkSelection;
    imageWidth?: number;
    imageHeight?: number;
    zoom?: number;
  }>(),
  {
    colour: DEFAULT_MARK_COLOUR,
    width: DEFAULT_MARK_WIDTH,
    fill: false,
    opacity: 1,
    disabled: false,
    selected: null,
    imageWidth: 1000,
    imageHeight: 1000,
    zoom: 1,
  },
);

const emit = defineEmits<{
  'update:shapes': [shapes: MarkShape[]];
  'update:labels': [labels: MarkLabel[]];
  'update:hide': [hide: MarkHide];
  'update:selected': [selected: MarkSelection];
  'add-shape': [shape: MarkShape];
  'add-label': [label: MarkLabel];
  'add-hide': [area: MarkHideArea];
  remove: [selection: NonNullable<MarkSelection>];
  commit: [];
}>();

const W = computed(() => (Number.isFinite(props.imageWidth) && props.imageWidth > 0 ? props.imageWidth : 1000));
const H = computed(() => (Number.isFinite(props.imageHeight) && props.imageHeight > 0 ? props.imageHeight : 1000));
const shortSide = computed(() => Math.min(W.value, H.value));

const trace = ref<Point[]>([]);
const draftHide = ref<MarkHideArea | null>(null);
const draggingTool = ref<MarkShapeTool | 'hide' | null>(null);
let cancelCleanup: (() => void) | null = null;

function isSelected(kind: 'hide' | 'shape' | 'label', index: number): boolean {
  return props.selected?.kind === kind && props.selected.index === index;
}

function shapeStroke(shape: MarkShape): number {
  return Math.max(1, shape.width * shortSide.value);
}

function pointsPath(points: Point[]): string {
  return points.map((p, i) => `${i === 0 ? 'M' : 'L'}${p.x * W.value} ${p.y * H.value}`).join(' ');
}

function arrowHeadPoints(points: Point[], strokeWidth: number): string {
  if (points.length < 2) return '';
  const a = points[0]!;
  const b = points[points.length - 1]!;
  const ax = a.x * W.value;
  const ay = a.y * H.value;
  const bx = b.x * W.value;
  const by = b.y * H.value;
  const dx = bx - ax;
  const dy = by - ay;
  const len = Math.hypot(dx, dy);
  if (len < 1) return '';
  const ux = dx / len;
  const uy = dy / len;
  const headLen = Math.max(10, strokeWidth * 3.8);
  const wing = headLen * 0.55;
  const lx = bx - ux * headLen - uy * wing;
  const ly = by - uy * headLen + ux * wing;
  const rx = bx - ux * headLen + uy * wing;
  const ry = by - uy * headLen - ux * wing;
  return `${bx},${by} ${lx},${ly} ${rx},${ry}`;
}

function shapeRect(points: Point[]) {
  const a = points[0] ?? { x: 0, y: 0 };
  const b = points[points.length - 1] ?? a;
  const x = Math.min(a.x, b.x) * W.value;
  const y = Math.min(a.y, b.y) * H.value;
  const w = Math.abs(b.x - a.x) * W.value;
  const h = Math.abs(b.y - a.y) * H.value;
  return { x, y, w, h, cx: x + w / 2, cy: y + h / 2, rx: w / 2, ry: h / 2 };
}

function shapeOutline(shape: MarkShape) {
  const xs = shape.points.map((p) => p.x * W.value);
  const ys = shape.points.map((p) => p.y * H.value);
  const pad = shapeStroke(shape) / 2 + 4;
  const x = Math.min(...xs) - pad;
  const y = Math.min(...ys) - pad;
  return { x, y, w: Math.max(...xs) + pad - x, h: Math.max(...ys) + pad - y };
}

function labelLines(label: MarkLabel): string[] {
  return (label.text || ' ').split('\n');
}

function labelFontSize(label: MarkLabel): number {
  return Math.max(8, label.size * H.value);
}

function labelBox(label: MarkLabel) {
  const size = labelFontSize(label);
  const lines = labelLines(label);
  const longest = Math.max(1, ...lines.map((line) => line.length));
  const w = Math.max(size, longest * size * 0.58) + 12;
  const h = lines.length * size * 1.2 + 8;
  return { x: label.x * W.value - w / 2, y: label.y * H.value - h / 2, w, h };
}

function hideFill(mode: MarkHide['mode']): string {
  if (mode === 'opaque') return 'var(--redact, #1d1d1f)';
  if (mode === 'pixelate') return 'rgb(29 29 31 / 0.42)';
  return 'rgb(29 29 31 / 0.28)';
}

function pointFromEvent(event: PointerEvent, el: Element): Point {
  const rect = el.getBoundingClientRect();
  const rw = rect.width || W.value * props.zoom;
  const rh = rect.height || H.value * props.zoom;
  return {
    x: Math.min(1, Math.max(0, (event.clientX - rect.left) / rw)),
    y: Math.min(1, Math.max(0, (event.clientY - rect.top) / rh)),
  };
}

function clearDrag() {
  cancelCleanup?.();
  cancelCleanup = null;
  trace.value = [];
  draftHide.value = null;
  draggingTool.value = null;
}

function selectMark(kind: 'hide' | 'shape' | 'label', index: number, event: PointerEvent) {
  if (props.disabled) return;
  if (props.tool !== 'select') return;
  event.stopPropagation();
  emit('update:selected', { kind, index });
  if (kind !== 'hide') return;
  const current = props.hide.areas[index];
  const root = (event.currentTarget as Element).closest('.mark-layer') as HTMLElement | null;
  if (!current || !root) return;
  const start = pointFromEvent(event, root);
  const baseX = current.x;
  const baseY = current.y;
  let moved = false;

  const onMove = (m: PointerEvent) => {
    const pt = pointFromEvent(m, root);
    const dx = (pt.x - start.x) * W.value;
    const dy = (pt.y - start.y) * H.value;
    if (Math.abs(dx) < 0.5 && Math.abs(dy) < 0.5) return;
    moved = true;
    const clamped = clampArea({ ...current, x: baseX + dx, y: baseY + dy }, W.value, H.value);
    const areas = props.hide.areas.map((a, i) => (i === index ? clamped : a));
    emit('update:hide', { mode: props.hide.mode, areas });
  };
  const cleanup = () => {
    root.removeEventListener('pointermove', onMove);
    root.removeEventListener('pointerup', onUp);
    root.removeEventListener('pointercancel', cleanup);
  };
  const onUp = () => {
    cleanup();
    if (moved) emit('commit');
  };
  root.addEventListener('pointermove', onMove);
  root.addEventListener('pointerup', onUp);
  root.addEventListener('pointercancel', cleanup);
}

function onPointerDown(event: PointerEvent) {
  if (props.disabled || event.button !== 0) return;
  const el = event.currentTarget as HTMLElement;
  el.focus?.({ preventScroll: true });

  if (props.tool === 'select') {
    emit('update:selected', null);
    return;
  }

  const start = pointFromEvent(event, el);

  if (props.tool === 'text') {
    const label: MarkLabel = {
      text: 'Your text',
      x: start.x,
      y: start.y,
      size: DEFAULT_LABEL_SIZE,
      colour: props.colour,
      opacity: props.opacity,
      angle: 0,
      tile: false,
      bold: true,
    };
    const next = [...props.labels, label];
    emit('update:labels', next);
    emit('add-label', label);
    emit('update:selected', { kind: 'label', index: next.length - 1 });
    emit('commit');
    return;
  }

  clearDrag();
  try {
    el.setPointerCapture?.(event.pointerId);
  } catch {
    // Synthetic test pointer events may not carry an active pointer id.
  }

  if (props.tool === 'hide') {
    draggingTool.value = 'hide';
    const x0 = start.x * W.value;
    const y0 = start.y * H.value;
    draftHide.value = { x: x0, y: y0, w: 0, h: 0 };

    const onMove = (m: PointerEvent) => {
      if (draggingTool.value !== 'hide') return;
      const pt = pointFromEvent(m, el);
      const x = pt.x * W.value;
      const y = pt.y * H.value;
      const left = Math.max(0, Math.min(x0, x));
      const top = Math.max(0, Math.min(y0, y));
      draftHide.value = {
        x: left,
        y: top,
        w: Math.min(W.value, Math.max(x0, x)) - left,
        h: Math.min(H.value, Math.max(y0, y)) - top,
      };
    };

    const cleanup = () => {
      el.removeEventListener('pointermove', onMove);
      el.removeEventListener('pointerup', onUp);
      el.removeEventListener('pointercancel', onCancel);
    };

    const onCancel = () => clearDrag();

    const onUp = () => {
      const area = draftHide.value;
      clearDrag();
      if (area && area.w > 3 && area.h > 3) {
        const clamped = clampArea(area, W.value, H.value);
        const areas = [...props.hide.areas, clamped];
        emit('update:hide', { mode: props.hide.mode, areas });
        emit('add-hide', clamped);
        emit('update:selected', { kind: 'hide', index: areas.length - 1 });
        emit('commit');
      } else {
        emit('update:selected', null);
      }
    };

    cancelCleanup = cleanup;
    el.addEventListener('pointermove', onMove);
    el.addEventListener('pointerup', onUp);
    el.addEventListener('pointercancel', onCancel);
    return;
  }

  if (isShapeTool(props.tool)) {
    const kind = props.tool;
    draggingTool.value = kind;
    trace.value = [start];

    const onMove = (m: PointerEvent) => {
      if (draggingTool.value !== kind) return;
      const pt = pointFromEvent(m, el);
      trace.value = kind === 'polyline' ? [...trace.value, pt] : [trace.value[0]!, pt];
    };

    const cleanup = () => {
      el.removeEventListener('pointermove', onMove);
      el.removeEventListener('pointerup', onUp);
      el.removeEventListener('pointercancel', onCancel);
    };

    const onCancel = () => clearDrag();

    const onUp = () => {
      const pts = trace.value;
      const rect = el.getBoundingClientRect();
      const rw = rect.width || W.value * props.zoom;
      const rh = rect.height || H.value * props.zoom;
      clearDrag();
      if (pts.length < 2) return;
      const first = pts[0]!;
      const last = pts[pts.length - 1]!;
      if (kind !== 'polyline' && Math.hypot((last.x - first.x) * rw, (last.y - first.y) * rh) < 5) return;
      const shape: MarkShape = {
        kind,
        points: pts,
        colour: props.colour,
        width: props.width,
        fill: props.fill && isFillableKind(kind) ? props.colour : null,
        opacity: props.opacity,
      };
      const next = [...props.shapes, shape];
      emit('update:shapes', next);
      emit('add-shape', shape);
      emit('update:selected', { kind: 'shape', index: next.length - 1 });
      emit('commit');
    };

    cancelCleanup = cleanup;
    el.addEventListener('pointermove', onMove);
    el.addEventListener('pointerup', onUp);
    el.addEventListener('pointercancel', onCancel);
  }
}

function onKeydown(event: KeyboardEvent) {
  if (props.disabled) return;
  const target = event.target as HTMLElement | null;
  if (target && (target.tagName === 'INPUT' || target.tagName === 'TEXTAREA' || target.isContentEditable)) return;

  if (event.key === 'Escape') {
    if (draggingTool.value !== null) {
      event.preventDefault();
      event.stopPropagation();
      clearDrag();
      return;
    }
    if (props.selected) {
      event.preventDefault();
      emit('update:selected', null);
    }
    return;
  }

  if ((event.key === 'Delete' || event.key === 'Backspace') && props.selected) {
    event.preventDefault();
    event.stopPropagation();
    const sel = props.selected;
    if (sel.kind === 'hide') {
      const areas = props.hide.areas.filter((_, i) => i !== sel.index);
      emit('update:hide', { mode: props.hide.mode, areas });
    } else if (sel.kind === 'shape') {
      emit(
        'update:shapes',
        props.shapes.filter((_, i) => i !== sel.index),
      );
    } else {
      emit(
        'update:labels',
        props.labels.filter((_, i) => i !== sel.index),
      );
    }
    emit('remove', sel);
    emit('update:selected', null);
    emit('commit');
  }
}

const cursorClass = computed(() => {
  if (props.disabled) return 'is-disabled';
  if (props.tool === 'select') return 'is-select';
  if (props.tool === 'text') return 'is-text';
  return 'is-draw';
});
</script>

<template>
  <div
    class="mark-layer"
    :class="cursorClass"
    tabindex="0"
    role="region"
    aria-label="Drawing area"
    :aria-disabled="disabled ? 'true' : undefined"
    @pointerdown="onPointerDown"
    @keydown="onKeydown"
  >
    <svg class="mark-svg" :viewBox="`0 0 ${W} ${H}`" preserveAspectRatio="none" aria-hidden="true">
      <g
        v-for="(area, i) in hide.areas"
        :key="`hide-${i}`"
        class="mark-item"
        :data-mark-kind="'hide'"
        :data-mark-index="i"
        :class="{ 'is-selected': isSelected('hide', i) }"
        @pointerdown="selectMark('hide', i, $event)"
      >
        <rect
          :x="area.x"
          :y="area.y"
          :width="area.w"
          :height="area.h"
          :fill="hideFill(hide.mode)"
          :stroke="hide.mode === 'opaque' ? 'none' : 'var(--ink, #1b263b)'"
          :stroke-dasharray="hide.mode === 'opaque' ? undefined : '6 4'"
        />
        <rect
          v-if="isSelected('hide', i)"
          class="selection-box"
          :x="area.x - 3"
          :y="area.y - 3"
          :width="area.w + 6"
          :height="area.h + 6"
        />
      </g>

      <g
        v-for="(shape, i) in shapes"
        :key="`shape-${i}`"
        class="mark-item"
        :data-mark-kind="'shape'"
        :data-mark-index="i"
        :opacity="shape.opacity"
        :class="{ 'is-selected': isSelected('shape', i) }"
        @pointerdown="selectMark('shape', i, $event)"
      >
        <rect
          v-if="shape.kind === 'rectangle'"
          v-bind="{
            x: shapeRect(shape.points).x,
            y: shapeRect(shape.points).y,
            width: shapeRect(shape.points).w,
            height: shapeRect(shape.points).h,
          }"
          :stroke="shape.colour"
          :stroke-width="shapeStroke(shape)"
          :fill="shape.fill ?? 'none'"
        />
        <ellipse
          v-else-if="shape.kind === 'ellipse'"
          :cx="shapeRect(shape.points).cx"
          :cy="shapeRect(shape.points).cy"
          :rx="shapeRect(shape.points).rx"
          :ry="shapeRect(shape.points).ry"
          :stroke="shape.colour"
          :stroke-width="shapeStroke(shape)"
          :fill="shape.fill ?? 'none'"
        />
        <g v-else-if="shape.kind === 'arrow'">
          <path
            :d="pointsPath(shape.points)"
            :stroke="shape.colour"
            :stroke-width="shapeStroke(shape)"
            stroke-linecap="round"
            fill="none"
          />
          <polygon
            v-if="arrowHeadPoints(shape.points, shapeStroke(shape))"
            :points="arrowHeadPoints(shape.points, shapeStroke(shape))"
            :fill="shape.colour"
          />
        </g>
        <path
          v-else
          :d="pointsPath(shape.points)"
          :stroke="shape.colour"
          :stroke-width="shapeStroke(shape)"
          stroke-linecap="round"
          stroke-linejoin="round"
          fill="none"
        />
        <rect
          v-if="isSelected('shape', i)"
          class="selection-box"
          :x="shapeOutline(shape).x"
          :y="shapeOutline(shape).y"
          :width="shapeOutline(shape).w"
          :height="shapeOutline(shape).h"
        />
      </g>

      <g
        v-for="(label, i) in labels"
        :key="`label-${i}`"
        class="mark-item"
        :data-mark-kind="'label'"
        :data-mark-index="i"
        :opacity="label.opacity"
        :class="{ 'is-selected': isSelected('label', i) }"
        :transform="label.angle ? `rotate(${label.angle} ${label.x * W} ${label.y * H})` : undefined"
        @pointerdown="selectMark('label', i, $event)"
      >
        <text
          :x="label.x * W"
          :y="label.y * H"
          :fill="label.colour"
          :font-size="labelFontSize(label)"
          :font-weight="label.bold ? 700 : 400"
          text-anchor="middle"
          dominant-baseline="middle"
        >
          <tspan
            v-for="(line, li) in labelLines(label)"
            :key="li"
            :x="label.x * W"
            :dy="li === 0 ? `${-((labelLines(label).length - 1) * 0.6)}em` : '1.2em'"
          >
            {{ line }}
          </tspan>
        </text>
        <rect
          v-if="isSelected('label', i)"
          class="selection-box"
          :x="labelBox(label).x"
          :y="labelBox(label).y"
          :width="labelBox(label).w"
          :height="labelBox(label).h"
        />
      </g>

      <rect v-if="draftHide" class="draft-hide" :x="draftHide.x" :y="draftHide.y" :width="draftHide.w" :height="draftHide.h" />

      <g v-if="trace.length > 1 && draggingTool && draggingTool !== 'hide'" class="draft-shape" :opacity="opacity">
        <rect
          v-if="draggingTool === 'rectangle'"
          :x="shapeRect(trace).x"
          :y="shapeRect(trace).y"
          :width="shapeRect(trace).w"
          :height="shapeRect(trace).h"
          :stroke="colour"
          :stroke-width="Math.max(1, width * shortSide)"
          :fill="fill ? colour : 'none'"
        />
        <ellipse
          v-else-if="draggingTool === 'ellipse'"
          :cx="shapeRect(trace).cx"
          :cy="shapeRect(trace).cy"
          :rx="shapeRect(trace).rx"
          :ry="shapeRect(trace).ry"
          :stroke="colour"
          :stroke-width="Math.max(1, width * shortSide)"
          :fill="fill ? colour : 'none'"
        />
        <g v-else-if="draggingTool === 'arrow'">
          <path
            :d="pointsPath(trace)"
            :stroke="colour"
            :stroke-width="Math.max(1, width * shortSide)"
            stroke-linecap="round"
            fill="none"
          />
          <polygon
            v-if="arrowHeadPoints(trace, Math.max(1, width * shortSide))"
            :points="arrowHeadPoints(trace, Math.max(1, width * shortSide))"
            :fill="colour"
          />
        </g>
        <path
          v-else
          :d="pointsPath(trace)"
          :stroke="colour"
          :stroke-width="Math.max(1, width * shortSide)"
          stroke-linecap="round"
          stroke-linejoin="round"
          fill="none"
        />
      </g>
    </svg>
  </div>
</template>

<style scoped>
.mark-layer {
  position: absolute;
  inset: 0;
  touch-action: none;
  outline: none;
}
.mark-layer:focus-visible {
  outline: 2px solid var(--focus);
  outline-offset: -2px;
}
.mark-layer.is-draw {
  cursor: crosshair;
}
.mark-layer.is-text {
  cursor: text;
}
.mark-layer.is-select {
  cursor: default;
}
.mark-layer.is-disabled {
  pointer-events: none;
  opacity: 0.7;
}
.mark-svg {
  width: 100%;
  height: 100%;
  display: block;
  overflow: visible;
}
.mark-item {
  pointer-events: all;
}
.mark-layer.is-select .mark-item {
  cursor: pointer;
}
.selection-box {
  fill: none;
  stroke: var(--focus, #1a7fd4);
  stroke-width: 2;
  stroke-dasharray: 6 4;
  vector-effect: non-scaling-stroke;
  pointer-events: none;
}
.draft-hide {
  fill: var(--mark, rgb(26 127 212 / 0.16));
  stroke: var(--focus, #1a7fd4);
  stroke-width: 1.5;
  stroke-dasharray: 5 3;
  vector-effect: non-scaling-stroke;
  pointer-events: none;
}
.draft-shape {
  pointer-events: none;
}
</style>
