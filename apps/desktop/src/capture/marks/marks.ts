/** Shared marking data, operation builder, safe serialisation and undo history for pictures. */
import type { Area } from '@/bindings/Area';
import type { MarkPlan } from '@/bindings/MarkPlan';
import type { ObscureMode } from '@/bindings/ObscureMode';
import type { Operation } from '@/bindings/Operation';
import type { Point } from '@/bindings/Point';
import type { ShapeKind } from '@/bindings/ShapeKind';

/** Matches the broker's cap on saved marks per take. */
export const MAX_MARKS = 500;
export const MAX_POINTS = 5000;
export const MAX_TEXT_LENGTH = 2000;
export const MAX_MARKS_BYTES = 4 << 20;
export const MARKS_VERSION = 1;

export const DEFAULT_MARK_COLOUR = '#d92d20';
export const DEFAULT_MARK_WIDTH = 0.008;
export const DEFAULT_LABEL_SIZE = 0.07;
export const DEFAULT_LABEL_COLOUR = '#ffffff';

export type MarkTool =
  | 'select'
  | 'rectangle'
  | 'ellipse'
  | 'line'
  | 'arrow'
  | 'polyline'
  | 'highlight'
  | 'step'
  | 'callout'
  | 'spotlight'
  | 'magnify'
  | 'text'
  | 'hide';
export type MarkShapeTool = Extract<
  MarkTool,
  'rectangle' | 'ellipse' | 'line' | 'arrow' | 'polyline' | 'highlight' | 'step' | 'callout' | 'spotlight' | 'magnify'
>;
export type MarkHideMode = ObscureMode;
export type MarkHideArea = Area;

/** Points are fractions of the picture; width is a fraction of its shorter side. */
export interface MarkShape {
  kind: ShapeKind;
  points: Point[];
  colour: string;
  width: number;
  fill: string | null;
  opacity: number;
  text?: string;
}

/** Position and size are fractions of the picture, centred on `(x, y)`. */
export interface MarkLabel {
  text: string;
  x: number;
  y: number;
  size: number;
  colour: string;
  opacity: number;
  angle: number;
  tile: boolean;
  bold: boolean;
}

/** Hidden areas are stored in picture pixels and clamped to the shown dimensions. */
export interface MarkHide {
  areas: MarkHideArea[];
  mode: MarkHideMode;
}

export interface MarkState {
  hide: MarkHide;
  shapes: MarkShape[];
  labels: MarkLabel[];
}

export type MarkSelection = { kind: 'hide' | 'shape' | 'label'; index: number } | null;

const HIDE_MODES: readonly MarkHideMode[] = ['opaque', 'blur', 'pixelate'];
const SHAPE_KINDS: readonly ShapeKind[] = [
  'rectangle',
  'ellipse',
  'line',
  'arrow',
  'polyline',
  'highlight',
  'step',
  'callout',
  'spotlight',
  'magnify',
];
const SHAPE_TOOLS: readonly MarkShapeTool[] = [
  'rectangle',
  'ellipse',
  'line',
  'arrow',
  'polyline',
  'highlight',
  'step',
  'callout',
  'spotlight',
  'magnify',
];
const HEX_COLOUR = /^#[0-9a-f]{3}([0-9a-f]{3}|[0-9a-f]{5})?$/i;

export function emptyMarkState(): MarkState {
  return { hide: { areas: [], mode: 'opaque' }, shapes: [], labels: [] };
}

export function cloneMarkState(state: MarkState): MarkState {
  return {
    hide: {
      mode: state.hide.mode,
      areas: state.hide.areas.map((a) => ({ x: a.x, y: a.y, w: a.w, h: a.h })),
    },
    shapes: state.shapes.map((s) => ({
      kind: s.kind,
      points: s.points.map((p) => ({ x: p.x, y: p.y })),
      colour: s.colour,
      width: s.width,
      fill: s.fill,
      opacity: s.opacity,
      ...(s.text !== undefined ? { text: s.text } : {}),
    })),
    labels: state.labels.map((l) => ({
      text: l.text,
      x: l.x,
      y: l.y,
      size: l.size,
      colour: l.colour,
      opacity: l.opacity,
      angle: l.angle,
      tile: l.tile,
      bold: l.bold,
    })),
  };
}

export function isShapeTool(tool: MarkTool): tool is MarkShapeTool {
  return (SHAPE_TOOLS as readonly string[]).includes(tool);
}

export function isFillableKind(kind: ShapeKind | MarkTool): boolean {
  return kind === 'rectangle' || kind === 'ellipse';
}

export function normaliseHex(value: string, fallback = DEFAULT_MARK_COLOUR): string {
  const trimmed = value.trim();
  const withHash = trimmed.startsWith('#') ? trimmed : `#${trimmed}`;
  return HEX_COLOUR.test(withHash) ? withHash.toLowerCase() : fallback;
}

export function clampFraction(value: number): number {
  if (!Number.isFinite(value)) return 0;
  return Math.min(1, Math.max(0, value));
}

export function clampOpacity(value: number): number {
  if (!Number.isFinite(value)) return 1;
  return Math.min(1, Math.max(0.05, value));
}

/** Keeps an area inside the picture, whole pixels only. Matches studio.ts clamp. */
export function clampArea(area: MarkHideArea, maxW: number, maxH: number): MarkHideArea {
  const W = Number.isFinite(maxW) && maxW > 0 ? maxW : 1;
  const H = Number.isFinite(maxH) && maxH > 0 ? maxH : 1;
  const w = Math.max(1, Math.min(W, Math.round(Number.isFinite(area.w) ? area.w : 1)));
  const h = Math.max(1, Math.min(H, Math.round(Number.isFinite(area.h) ? area.h : 1)));
  const x = Math.round(Math.min(W - w, Math.max(0, Number.isFinite(area.x) ? area.x : 0)));
  const y = Math.round(Math.min(H - h, Math.max(0, Number.isFinite(area.y) ? area.y : 0)));
  return { x, y, w, h };
}

/**
 * Turns marks into the exact ordered Operation[] emitted by Picture Studio.
 * Empty or whitespace-only labels are skipped to match `lib/studio.ts`.
 */
export function buildMarkOperations(state: MarkState): Operation[] {
  const out: Operation[] = [];
  if (state.hide.areas.length) out.push({ op: 'obscure', areas: state.hide.areas, mode: state.hide.mode });
  for (const p of state.shapes) out.push({ op: 'shape-overlay', ...p, fill: p.fill ?? undefined });
  for (const l of state.labels) if (l.text.trim()) out.push({ op: 'text-overlay', ...l });
  return out;
}

export function markCount(state: MarkState): number {
  return state.hide.areas.length + state.shapes.length + state.labels.length;
}

export function hasMarks(state: MarkState): boolean {
  return markCount(state) > 0;
}

/** Serialises marks in the broker's `MarkPlan` format for `marks.json`, including real picture size. */
export function serialiseMarks(state: MarkState, width = 0, height = 0): string {
  const plan: MarkPlan = {
    version: MARKS_VERSION,
    width: Number.isFinite(width) && width > 0 ? Math.round(width) : 0,
    height: Number.isFinite(height) && height > 0 ? Math.round(height) : 0,
    operations: buildMarkOperations(state).slice(0, MAX_MARKS),
  };
  return JSON.stringify(plan);
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function finiteIn(value: unknown, min: number, max: number): number | null {
  return typeof value === 'number' && Number.isFinite(value) && value >= min && value <= max ? value : null;
}

function validHex(value: unknown): string | null {
  if (typeof value !== 'string') return null;
  const trimmed = value.trim();
  return HEX_COLOUR.test(trimmed) ? trimmed.toLowerCase() : null;
}

function parseArea(value: unknown): MarkHideArea | null {
  if (!isRecord(value)) return null;
  const x = finiteIn(value.x, 0, 1_000_000);
  const y = finiteIn(value.y, 0, 1_000_000);
  const w = finiteIn(value.w, Number.MIN_VALUE, 1_000_000);
  const h = finiteIn(value.h, Number.MIN_VALUE, 1_000_000);
  if (x === null || y === null || w === null || h === null || w <= 0 || h <= 0) return null;
  return { x, y, w, h };
}

function parsePoint(value: unknown): Point | null {
  if (!isRecord(value)) return null;
  const x = finiteIn(value.x, -10, 11);
  const y = finiteIn(value.y, -10, 11);
  if (x === null || y === null) return null;
  return { x, y };
}

function parseHideMode(value: unknown): MarkHideMode | null {
  return typeof value === 'string' && (HIDE_MODES as readonly string[]).includes(value) ? (value as MarkHideMode) : null;
}

function parseShapeKind(value: unknown): ShapeKind | null {
  return typeof value === 'string' && (SHAPE_KINDS as readonly string[]).includes(value) ? (value as ShapeKind) : null;
}

function parseShapeOp(op: Record<string, unknown>): MarkShape | null {
  const kind = parseShapeKind(op.kind);
  const colour = validHex(op.colour);
  const width = finiteIn(op.width, Number.MIN_VALUE, 1);
  if (!kind || !colour || width === null || width <= 0 || !Array.isArray(op.points)) return null;
  if (op.points.length < 2 || op.points.length > MAX_POINTS) return null;
  const points: Point[] = [];
  for (const item of op.points) {
    const pt = parsePoint(item);
    if (!pt) return null;
    points.push(pt);
  }
  const fill = op.fill === undefined || op.fill === null ? null : validHex(op.fill);
  if (op.fill !== undefined && op.fill !== null && fill === null) return null;
  const opacity = op.opacity === undefined ? 1 : finiteIn(op.opacity, 0.05, 1);
  if (opacity === null) return null;
  const text = typeof op.text === 'string' && op.text.trim() ? op.text.slice(0, MAX_TEXT_LENGTH) : undefined;
  return { kind, points, colour, width, fill, opacity, ...(text !== undefined ? { text } : {}) };
}

function parseLabelOp(op: Record<string, unknown>): MarkLabel | null {
  if (typeof op.text !== 'string') return null;
  const text = op.text.slice(0, MAX_TEXT_LENGTH);
  if (!text.trim()) return null;
  const x = finiteIn(op.x, -10, 11);
  const y = finiteIn(op.y, -10, 11);
  const size = finiteIn(op.size, Number.MIN_VALUE, 1);
  const colour = validHex(op.colour);
  if (x === null || y === null || size === null || size <= 0 || !colour) return null;
  const opacity = op.opacity === undefined ? 1 : finiteIn(op.opacity, 0.05, 1);
  const angle = op.angle === undefined ? 0 : finiteIn(op.angle, -180, 180);
  if (opacity === null || angle === null) return null;
  const tile = op.tile === undefined ? false : typeof op.tile === 'boolean' ? op.tile : null;
  const bold = op.bold === undefined ? false : typeof op.bold === 'boolean' ? op.bold : null;
  if (tile === null || bold === null) return null;
  return { text, x, y, size, colour, opacity, angle, tile, bold };
}

/**
 * Safely parses `marks.json` (`MarkPlan`) back into a `MarkState`.
 * Drops malformed or over-limit entries and never throws.
 */
export function parseMarks(raw: string | null | undefined): MarkState {
  const out = emptyMarkState();
  if (typeof raw !== 'string' || !raw.trim() || raw.length > MAX_MARKS_BYTES) return out;
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw);
  } catch {
    return out;
  }
  if (!isRecord(parsed) || !Array.isArray(parsed.operations)) return out;
  if (parsed.version !== undefined && parsed.version !== MARKS_VERSION) return out;

  const limit = Math.min(parsed.operations.length, MAX_MARKS);
  let sawObscure = false;
  for (let i = 0; i < limit; i++) {
    const op = parsed.operations[i];
    if (!isRecord(op) || typeof op.op !== 'string') continue;
    if (op.op === 'obscure') {
      const mode = parseHideMode(op.mode);
      if (!mode || !Array.isArray(op.areas)) continue;
      if (!sawObscure) {
        out.hide.mode = mode;
        sawObscure = true;
      }
      for (const item of op.areas) {
        if (out.hide.areas.length >= MAX_MARKS) break;
        const area = parseArea(item);
        if (area) out.hide.areas.push(area);
      }
    } else if (op.op === 'shape-overlay') {
      const shape = parseShapeOp(op);
      if (shape) out.shapes.push(shape);
    } else if (op.op === 'text-overlay') {
      const label = parseLabelOp(op);
      if (label) out.labels.push(label);
    }
  }
  return out;
}

function canAddOperation(state: MarkState, addsOp: boolean): boolean {
  if (!addsOp) return true;
  return buildMarkOperations(state).length < MAX_MARKS;
}

export function addShape(state: MarkState, shape: MarkShape): MarkState {
  if (!canAddOperation(state, true)) return state;
  const next = cloneMarkState(state);
  const nextStepNumber = shape.kind === 'step' ? next.shapes.filter((s) => s.kind === 'step').length + 1 : 0;
  const text =
    shape.kind === 'step'
      ? shape.text?.trim() || String(nextStepNumber)
      : shape.text !== undefined && shape.text.trim()
        ? shape.text.slice(0, MAX_TEXT_LENGTH)
        : undefined;
  next.shapes.push({
    kind: shape.kind,
    points: shape.points.slice(0, MAX_POINTS).map((p) => ({ x: p.x, y: p.y })),
    colour: normaliseHex(shape.colour),
    width: Math.min(1, Math.max(0.001, Number.isFinite(shape.width) ? shape.width : DEFAULT_MARK_WIDTH)),
    fill: shape.fill ? normaliseHex(shape.fill) : null,
    opacity: clampOpacity(shape.opacity),
    ...(text !== undefined ? { text } : {}),
  });
  return next;
}

export function updateShape(state: MarkState, index: number, patch: Partial<MarkShape>): MarkState {
  if (index < 0 || index >= state.shapes.length) return state;
  const next = cloneMarkState(state);
  const current = next.shapes[index]!;
  next.shapes[index] = {
    kind: patch.kind ?? current.kind,
    points: patch.points ? patch.points.slice(0, MAX_POINTS).map((p) => ({ x: p.x, y: p.y })) : current.points,
    colour: patch.colour !== undefined ? normaliseHex(patch.colour, current.colour) : current.colour,
    width: patch.width !== undefined && Number.isFinite(patch.width) ? Math.min(1, Math.max(0.001, patch.width)) : current.width,
    fill: patch.fill === undefined ? current.fill : patch.fill ? normaliseHex(patch.fill, current.colour) : null,
    opacity: patch.opacity !== undefined ? clampOpacity(patch.opacity) : current.opacity,
  };
  return next;
}

/** Renumbers step badges sequentially (1, 2, 3...) so deleting a step keeps the sequence accurate. */
export function renumberSteps(shapes: readonly MarkShape[]): MarkShape[] {
  let n = 0;
  return shapes.map((s) => {
    if (s.kind !== 'step') return s;
    n += 1;
    return { ...s, text: String(n) };
  });
}

export function removeShape(state: MarkState, index: number): MarkState {
  if (index < 0 || index >= state.shapes.length) return state;
  const next = cloneMarkState(state);
  const removed = next.shapes.splice(index, 1)[0];
  if (removed?.kind === 'step') {
    next.shapes = renumberSteps(next.shapes);
  }
  return next;
}

export function addLabel(state: MarkState, label: MarkLabel): MarkState {
  const addsOp = label.text.trim().length > 0;
  if (!canAddOperation(state, addsOp)) return state;
  const next = cloneMarkState(state);
  next.labels.push({
    text: label.text.slice(0, MAX_TEXT_LENGTH),
    x: clampFraction(label.x),
    y: clampFraction(label.y),
    size: Math.min(1, Math.max(0.01, Number.isFinite(label.size) ? label.size : DEFAULT_LABEL_SIZE)),
    colour: normaliseHex(label.colour, DEFAULT_LABEL_COLOUR),
    opacity: clampOpacity(label.opacity),
    angle: Number.isFinite(label.angle) ? Math.min(180, Math.max(-180, label.angle)) : 0,
    tile: !!label.tile,
    bold: !!label.bold,
  });
  return next;
}

export function updateLabel(state: MarkState, index: number, patch: Partial<MarkLabel>): MarkState {
  if (index < 0 || index >= state.labels.length) return state;
  const next = cloneMarkState(state);
  const current = next.labels[index]!;
  next.labels[index] = {
    text: patch.text !== undefined ? patch.text.slice(0, MAX_TEXT_LENGTH) : current.text,
    x: patch.x !== undefined ? clampFraction(patch.x) : current.x,
    y: patch.y !== undefined ? clampFraction(patch.y) : current.y,
    size: patch.size !== undefined && Number.isFinite(patch.size) ? Math.min(1, Math.max(0.01, patch.size)) : current.size,
    colour: patch.colour !== undefined ? normaliseHex(patch.colour, current.colour) : current.colour,
    opacity: patch.opacity !== undefined ? clampOpacity(patch.opacity) : current.opacity,
    angle: patch.angle !== undefined && Number.isFinite(patch.angle) ? Math.min(180, Math.max(-180, patch.angle)) : current.angle,
    tile: patch.tile !== undefined ? !!patch.tile : current.tile,
    bold: patch.bold !== undefined ? !!patch.bold : current.bold,
  };
  return next;
}

export function removeLabel(state: MarkState, index: number): MarkState {
  if (index < 0 || index >= state.labels.length) return state;
  const next = cloneMarkState(state);
  next.labels.splice(index, 1);
  return next;
}

export function addHideArea(state: MarkState, area: MarkHideArea, maxW?: number, maxH?: number): MarkState {
  if (state.hide.areas.length >= MAX_MARKS) return state;
  const addsOp = state.hide.areas.length === 0;
  if (!canAddOperation(state, addsOp)) return state;
  const next = cloneMarkState(state);
  const saved =
    maxW !== undefined && maxH !== undefined ? clampArea(area, maxW, maxH) : { x: area.x, y: area.y, w: area.w, h: area.h };
  next.hide.areas.push(saved);
  return next;
}

export function updateHideArea(state: MarkState, index: number, area: MarkHideArea, maxW?: number, maxH?: number): MarkState {
  if (index < 0 || index >= state.hide.areas.length) return state;
  const next = cloneMarkState(state);
  next.hide.areas[index] =
    maxW !== undefined && maxH !== undefined ? clampArea(area, maxW, maxH) : { x: area.x, y: area.y, w: area.w, h: area.h };
  return next;
}

export function removeHideArea(state: MarkState, index: number): MarkState {
  if (index < 0 || index >= state.hide.areas.length) return state;
  const next = cloneMarkState(state);
  next.hide.areas.splice(index, 1);
  return next;
}

export function setHideMode(state: MarkState, mode: MarkHideMode): MarkState {
  if (state.hide.mode === mode) return state;
  const next = cloneMarkState(state);
  next.hide.mode = mode;
  return next;
}

export function removeMarkAt(state: MarkState, selection: MarkSelection): MarkState {
  if (!selection) return state;
  if (selection.kind === 'hide') return removeHideArea(state, selection.index);
  if (selection.kind === 'shape') return removeShape(state, selection.index);
  return removeLabel(state, selection.index);
}

export function clearMarks(state: MarkState): MarkState {
  return { hide: { areas: [], mode: state.hide.mode }, shapes: [], labels: [] };
}

export interface MarkHistory {
  current(): MarkState;
  push(next: MarkState): MarkState;
  undo(): MarkState | null;
  redo(): MarkState | null;
  reset(initial?: MarkState): MarkState;
  canUndo(): boolean;
  canRedo(): boolean;
  size(): number;
}

/** Bounded undo/redo stack for mark edits. Stored snapshots are isolated from caller mutations. */
export function createMarkHistory(initial: MarkState = emptyMarkState(), limit = 100): MarkHistory {
  const maxSteps = Math.max(1, Math.floor(limit));
  let past: MarkState[] = [];
  let now: MarkState = cloneMarkState(initial);
  let future: MarkState[] = [];
  let lastKey = JSON.stringify(now);

  return {
    current: () => cloneMarkState(now),
    push(next: MarkState) {
      const copy = cloneMarkState(next);
      const key = JSON.stringify(copy);
      if (key === lastKey) return cloneMarkState(now);
      past.push(now);
      if (past.length > maxSteps) past.shift();
      now = copy;
      lastKey = key;
      future = [];
      return cloneMarkState(now);
    },
    undo() {
      const previous = past.pop();
      if (!previous) return null;
      future.push(now);
      now = previous;
      lastKey = JSON.stringify(now);
      return cloneMarkState(now);
    },
    redo() {
      const next = future.pop();
      if (!next) return null;
      past.push(now);
      now = next;
      lastKey = JSON.stringify(now);
      return cloneMarkState(now);
    },
    reset(next: MarkState = emptyMarkState()) {
      past = [];
      future = [];
      now = cloneMarkState(next);
      lastKey = JSON.stringify(now);
      return cloneMarkState(now);
    },
    canUndo: () => past.length > 0,
    canRedo: () => future.length > 0,
    size: () => past.length + 1 + future.length,
  };
}
