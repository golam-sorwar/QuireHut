/** Pure state and geometry helpers for recording annotations and speaker notes. No DOM or native imports. */

export type DrawTool = 'pen' | 'arrow' | 'box';

export const DRAW_COLOURS = ['#ef4444', '#2563eb'] as const;
export type DrawColour = (typeof DRAW_COLOURS)[number];

export const DEFAULT_STROKE_WIDTH = 3;
export const MAX_STROKES = 1000;
export const MIN_NOTES_FONT_SIZE = 12;
export const MAX_NOTES_FONT_SIZE = 48;
export const DEFAULT_NOTES_FONT_SIZE = 18;
export const MIN_NOTES_SCROLL_SPEED = 0;
export const MAX_NOTES_SCROLL_SPEED = 200;

export interface DrawPoint {
  x: number;
  y: number;
}

export interface DrawStroke {
  id: string;
  tool: DrawTool;
  colour: string;
  points: DrawPoint[];
  width: number;
}

export interface DrawState {
  active: boolean;
  tool: DrawTool;
  colour: string;
  strokes: DrawStroke[];
}

export interface DrawCapabilities {
  clickThroughSupported: boolean;
}

export interface DrawAvailability {
  available: boolean;
  reason: string;
}

export interface BoxGeometry {
  x: number;
  y: number;
  width: number;
  height: number;
}

function copyStroke(stroke: DrawStroke): DrawStroke {
  const width = Number.isFinite(stroke.width) && stroke.width > 0 ? stroke.width : DEFAULT_STROKE_WIDTH;
  const colour = DRAW_COLOURS.includes(stroke.colour as DrawColour) ? stroke.colour : DRAW_COLOURS[0];
  return {
    id: stroke.id,
    tool: stroke.tool,
    colour,
    width,
    points: stroke.points
      .filter((point) => Number.isFinite(point.x) && Number.isFinite(point.y))
      .map((point) => ({ x: point.x, y: point.y })),
  };
}

/** Creates an inactive drawing state so clicks always pass through until drawing starts. */
export function createDrawState(initial: Partial<DrawState> = {}): DrawState {
  const colour = initial.colour && DRAW_COLOURS.includes(initial.colour as DrawColour) ? initial.colour : DRAW_COLOURS[0];
  const tool: DrawTool = initial.tool === 'arrow' || initial.tool === 'box' ? initial.tool : 'pen';
  const strokes = Array.isArray(initial.strokes) ? initial.strokes.slice(0, MAX_STROKES).map(copyStroke) : [];
  return {
    active: initial.active === true,
    tool,
    colour,
    strokes,
  };
}

/** Activates drawing mode while keeping the chosen tool, colour, and existing strokes. */
export function enterDrawMode(state: DrawState): DrawState {
  return {
    ...state,
    active: true,
    strokes: state.strokes.map(copyStroke),
  };
}

/** Leaves drawing mode so clicks pass straight through the overlay again. */
export function leaveDrawMode(state: DrawState): DrawState {
  return {
    ...state,
    active: false,
    strokes: state.strokes.map(copyStroke),
  };
}

/** Appends a stroke without mutating the previous state or exceeding `MAX_STROKES`. */
export function addStroke(state: DrawState, stroke: DrawStroke): DrawState {
  const next = copyStroke(stroke);
  if (next.points.length === 0) return { ...state, strokes: state.strokes.map(copyStroke) };
  const kept = state.strokes.length >= MAX_STROKES ? state.strokes.slice(state.strokes.length - MAX_STROKES + 1) : state.strokes;
  return {
    ...state,
    strokes: [...kept.map(copyStroke), next],
  };
}

/** Removes the most recently added stroke. */
export function undoStroke(state: DrawState): DrawState {
  if (state.strokes.length === 0) return { ...state, strokes: [] };
  return {
    ...state,
    strokes: state.strokes.slice(0, -1).map(copyStroke),
  };
}

/** Clears every stroke from the overlay while keeping tool, colour, and mode unchanged. */
export function clearStrokes(state: DrawState): DrawState {
  return {
    ...state,
    strokes: [],
  };
}

/** Reports honestly whether drawing while recording can run on this desktop. */
export function drawAvailable(capabilities: DrawCapabilities): DrawAvailability {
  if (capabilities.clickThroughSupported) {
    return { available: true, reason: '' };
  }
  return {
    available: false,
    reason: 'Drawing while recording is unavailable on this desktop because click-through overlays are not supported.',
  };
}

/** Clamps speaker notes font size to a readable range (`12..=48` px). */
export function clampNotesFontSize(px: number): number {
  if (!Number.isFinite(px)) return DEFAULT_NOTES_FONT_SIZE;
  return Math.min(MAX_NOTES_FONT_SIZE, Math.max(MIN_NOTES_FONT_SIZE, Math.round(px)));
}

/** Clamps speaker notes auto-scroll speed to `0..=200` pixels per second. */
export function clampNotesScrollSpeed(pxPerSec: number): number {
  if (!Number.isFinite(pxPerSec)) return MIN_NOTES_SCROLL_SPEED;
  return Math.min(MAX_NOTES_SCROLL_SPEED, Math.max(MIN_NOTES_SCROLL_SPEED, Math.round(pxPerSec)));
}

/** Returns a plain warning before recording when speaker notes cannot be excluded from capture. */
export function notesExclusionNotice(canExclude: boolean): string {
  if (canExclude) return '';
  return 'These notes may appear in your recording because this desktop cannot hide this window from capture.';
}

/** Converts pen points into an SVG path string. */
export function strokePath(points: readonly DrawPoint[]): string {
  const first = points[0];
  if (!first) return '';
  let d = `M ${first.x} ${first.y}`;
  for (let i = 1; i < points.length; i += 1) {
    const point = points[i];
    if (point) d += ` L ${point.x} ${point.y}`;
  }
  return d;
}

/** Computes a normalised rectangle for a box stroke dragged in any direction. */
export function boxGeometry(start: DrawPoint, end: DrawPoint): BoxGeometry {
  return {
    x: Math.min(start.x, end.x),
    y: Math.min(start.y, end.y),
    width: Math.abs(end.x - start.x),
    height: Math.abs(end.y - start.y),
  };
}

/** Computes SVG polyline points for an arrow head pointing from `start` toward `end`. */
export function arrowHeadPoints(start: DrawPoint, end: DrawPoint, size: number = 14): string {
  const dx = end.x - start.x;
  const dy = end.y - start.y;
  const length = Math.hypot(dx, dy);
  if (length < 0.001) return '';
  const angle = Math.atan2(dy, dx);
  const spread = Math.PI / 6;
  const x1 = end.x - size * Math.cos(angle - spread);
  const y1 = end.y - size * Math.sin(angle - spread);
  const x2 = end.x - size * Math.cos(angle + spread);
  const y2 = end.y - size * Math.sin(angle + spread);
  return `${x1.toFixed(1)},${y1.toFixed(1)} ${end.x.toFixed(1)},${end.y.toFixed(1)} ${x2.toFixed(1)},${y2.toFixed(1)}`;
}
