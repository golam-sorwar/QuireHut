import type { FrameBackground } from '@/bindings/FrameBackground';
import type { Operation } from '@/bindings/Operation';

export type FrameBgKind = 'colour' | 'gradient' | 'picture';
export type FrameShape = 'rectangle' | 'ellipse';
export type FrameLayout = 'beside' | 'below' | 'free';

export interface FrameConfig {
  bgKind: FrameBgKind;
  colour: string;
  gradient: [string, string];
  padding: number;
  corner: number;
  shadow: boolean;
  shape: FrameShape;
  layout: FrameLayout;
  gap: number;
  backgroundInput?: number;
}

export interface FramePreset {
  id: string;
  name: string;
  config: FrameConfig;
}

export interface PlacedCapture {
  id: string;
  width: number;
  height: number;
  x?: number;
  y?: number;
}

export interface Rect {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface StorageLike {
  getItem(key: string): string | null;
  setItem(key: string, value: string): void;
}

export const FRAME_PRESETS_STORAGE_KEY = 'quirehut.frame.presets.v1';
export const MAX_FRAME_PRESETS = 32;
export const MAX_PRESET_NAME_LENGTH = 48;
export const MAX_PRESET_ID_LENGTH = 64;
export const MOST_FRAME_INPUT = 64;
export const MAX_FRAME_GAP = 512;

export const DEFAULT_FRAME_CONFIG: FrameConfig = {
  bgKind: 'colour',
  colour: '#ffffff',
  gradient: ['#e3f0ea', '#d6e4f0'],
  padding: 0.05,
  corner: 0,
  shadow: false,
  shape: 'rectangle',
  layout: 'beside',
  gap: 16,
};

export const BUILTIN_FRAME_PRESETS: FramePreset[] = [
  {
    id: 'builtin-clean',
    name: 'Clean',
    config: {
      ...DEFAULT_FRAME_CONFIG,
      gradient: [...DEFAULT_FRAME_CONFIG.gradient],
    },
  },
  {
    id: 'builtin-soft-mint',
    name: 'Soft mint',
    config: {
      bgKind: 'gradient',
      colour: '#e3f0ea',
      gradient: ['#e3f0ea', '#c7dfd4'],
      padding: 0.08,
      corner: 0.04,
      shadow: true,
      shape: 'rectangle',
      layout: 'beside',
      gap: 20,
    },
  },
  {
    id: 'builtin-slate',
    name: 'Slate card',
    config: {
      bgKind: 'gradient',
      colour: '#1b263b',
      gradient: ['#1b263b', '#334155'],
      padding: 0.1,
      corner: 0.05,
      shadow: true,
      shape: 'rectangle',
      layout: 'beside',
      gap: 24,
    },
  },
  {
    id: 'builtin-round',
    name: 'Round frame',
    config: {
      bgKind: 'colour',
      colour: '#ecefed',
      gradient: ['#ecefed', '#dce3df'],
      padding: 0.08,
      corner: 0.08,
      shadow: true,
      shape: 'ellipse',
      layout: 'beside',
      gap: 16,
    },
  },
];

function clamp(value: number, min: number, max: number): number {
  if (!Number.isFinite(value)) return min;
  if (value < min) return min;
  if (value > max) return max;
  return value;
}

function isBgKind(value: unknown): value is FrameBgKind {
  return value === 'colour' || value === 'gradient' || value === 'picture';
}

function isShape(value: unknown): value is FrameShape {
  return value === 'rectangle' || value === 'ellipse';
}

function isLayout(value: unknown): value is FrameLayout {
  return value === 'beside' || value === 'below' || value === 'free';
}

export function normalizeHexColour(value: unknown, fallback: string): string {
  if (typeof value !== 'string') return fallback;
  const trimmed = value.trim().toLowerCase();
  if (/^#[0-9a-f]{6}$/.test(trimmed)) return trimmed;
  if (/^#[0-9a-f]{3}$/.test(trimmed)) {
    const r = trimmed.charAt(1);
    const g = trimmed.charAt(2);
    const b = trimmed.charAt(3);
    return `#${r}${r}${g}${g}${b}${b}`;
  }
  return fallback;
}

function normalizeBackgroundInput(value: unknown): number | undefined {
  if (typeof value !== 'number' || !Number.isInteger(value)) return undefined;
  if (value < 1 || value > MOST_FRAME_INPUT) return undefined;
  return value;
}

export function cloneFrameConfig(config: FrameConfig): FrameConfig {
  const next: FrameConfig = {
    bgKind: config.bgKind,
    colour: config.colour,
    gradient: [config.gradient[0], config.gradient[1]],
    padding: config.padding,
    corner: config.corner,
    shadow: config.shadow,
    shape: config.shape,
    layout: config.layout,
    gap: config.gap,
  };
  if (config.backgroundInput !== undefined) {
    next.backgroundInput = config.backgroundInput;
  }
  return next;
}

export function normalizeFrameConfig(raw: Partial<Record<keyof FrameConfig, unknown>>): FrameConfig {
  const gradRaw = Array.isArray(raw.gradient) ? raw.gradient : [];
  const bgInput = normalizeBackgroundInput(raw.backgroundInput);
  const config: FrameConfig = {
    bgKind: isBgKind(raw.bgKind) ? raw.bgKind : DEFAULT_FRAME_CONFIG.bgKind,
    colour: normalizeHexColour(raw.colour, DEFAULT_FRAME_CONFIG.colour),
    gradient: [
      normalizeHexColour(gradRaw[0], DEFAULT_FRAME_CONFIG.gradient[0]),
      normalizeHexColour(gradRaw[1], DEFAULT_FRAME_CONFIG.gradient[1]),
    ],
    padding: clamp(typeof raw.padding === 'number' ? raw.padding : DEFAULT_FRAME_CONFIG.padding, 0, 1),
    corner: clamp(typeof raw.corner === 'number' ? raw.corner : DEFAULT_FRAME_CONFIG.corner, 0, 0.5),
    shadow: typeof raw.shadow === 'boolean' ? raw.shadow : DEFAULT_FRAME_CONFIG.shadow,
    shape: isShape(raw.shape) ? raw.shape : DEFAULT_FRAME_CONFIG.shape,
    layout: isLayout(raw.layout) ? raw.layout : DEFAULT_FRAME_CONFIG.layout,
    gap: Math.round(clamp(typeof raw.gap === 'number' ? raw.gap : DEFAULT_FRAME_CONFIG.gap, 0, MAX_FRAME_GAP)),
  };
  if (bgInput !== undefined) {
    config.backgroundInput = bgInput;
  }
  return config;
}

/** Converts UI frame settings into the engine's `Operation::Frame` payload. */
export function toFrameOperation(config: FrameConfig): Operation {
  const safe = normalizeFrameConfig(config);
  let background: FrameBackground;
  if (safe.bgKind === 'gradient') {
    background = [safe.gradient[0], safe.gradient[1]];
  } else if (safe.bgKind === 'picture' && safe.backgroundInput !== undefined) {
    background = safe.backgroundInput;
  } else {
    background = safe.colour;
  }
  return {
    op: 'frame',
    background,
    padding: safe.padding,
    corner: safe.corner,
    shadow: safe.shadow,
    shape: safe.shape,
  };
}

/** Matches the engine's padding rule: a fraction of the picture's shorter side on all four edges. */
export function computeFrameCanvasSize(
  width: number,
  height: number,
  padding: number,
): { width: number; height: number; padPx: number } {
  const iw = Number.isFinite(width) && width > 0 ? Math.round(width) : 0;
  const ih = Number.isFinite(height) && height > 0 ? Math.round(height) : 0;
  if (iw === 0 || ih === 0) return { width: 0, height: 0, padPx: 0 };
  const pad = clamp(padding, 0, 1);
  const padPx = Math.round(Math.min(iw, ih) * pad);
  return {
    width: iw + padPx * 2,
    height: ih + padPx * 2,
    padPx,
  };
}

function safeSize(value: number): number {
  if (!Number.isFinite(value) || value <= 0) return 0;
  return Math.round(value);
}

/** Arranges one or more captures of any size side-by-side, stacked, or freely placed. */
export function layoutCaptures(
  items: PlacedCapture[],
  layout: FrameLayout,
  gap: number,
): { width: number; height: number; placements: Array<{ id: string; rect: Rect }> } {
  if (items.length === 0) {
    return { width: 0, height: 0, placements: [] };
  }
  const safeGap = Math.round(clamp(gap, 0, MAX_FRAME_GAP));
  const sized = items.map((item) => ({
    id: item.id,
    width: safeSize(item.width),
    height: safeSize(item.height),
    x: item.x,
    y: item.y,
  }));

  if (layout === 'beside') {
    const height = sized.reduce((max, item) => Math.max(max, item.height), 0);
    let cursor = 0;
    const placements = sized.map((item, index) => {
      if (index > 0) cursor += safeGap;
      const rect: Rect = {
        x: cursor,
        y: Math.round((height - item.height) / 2),
        width: item.width,
        height: item.height,
      };
      cursor += item.width;
      return { id: item.id, rect };
    });
    return { width: cursor, height, placements };
  }

  if (layout === 'below') {
    const width = sized.reduce((max, item) => Math.max(max, item.width), 0);
    let cursor = 0;
    const placements = sized.map((item, index) => {
      if (index > 0) cursor += safeGap;
      const rect: Rect = {
        x: Math.round((width - item.width) / 2),
        y: cursor,
        width: item.width,
        height: item.height,
      };
      cursor += item.height;
      return { id: item.id, rect };
    });
    return { width, height: cursor, placements };
  }

  let fallbackX = 0;
  const raw = sized.map((item, index) => {
    const hasX = typeof item.x === 'number' && Number.isFinite(item.x);
    const hasY = typeof item.y === 'number' && Number.isFinite(item.y);
    const x = hasX ? Math.round(item.x as number) : fallbackX + (index > 0 ? safeGap : 0);
    const y = hasY ? Math.round(item.y as number) : 0;
    fallbackX = Math.max(fallbackX, x + item.width);
    return { id: item.id, rect: { x, y, width: item.width, height: item.height } };
  });

  const minX = raw.reduce((min, item) => Math.min(min, item.rect.x), 0);
  const minY = raw.reduce((min, item) => Math.min(min, item.rect.y), 0);
  const shiftX = minX < 0 ? -minX : 0;
  const shiftY = minY < 0 ? -minY : 0;

  const placements = raw.map((item) => ({
    id: item.id,
    rect: {
      x: item.rect.x + shiftX,
      y: item.rect.y + shiftY,
      width: item.rect.width,
      height: item.rect.height,
    },
  }));
  const width = placements.reduce((max, item) => Math.max(max, item.rect.x + item.rect.width), 0);
  const height = placements.reduce((max, item) => Math.max(max, item.rect.y + item.rect.height), 0);
  return { width, height, placements };
}

function toHexByte(value: number): string {
  return Math.round(clamp(value, 0, 255))
    .toString(16)
    .padStart(2, '0');
}

/**
 * Samples the 1-pixel ring immediately outside `area` and returns the average `#rrggbb` colour.
 * Safely clamps at image edges and returns `#ffffff` when no visible surrounding pixel exists.
 */
export function estimateAroundColour(rgba: Uint8ClampedArray | Uint8Array, width: number, height: number, area: Rect): string {
  const w = Number.isFinite(width) && width > 0 ? Math.floor(width) : 0;
  const h = Number.isFinite(height) && height > 0 ? Math.floor(height) : 0;
  if (w === 0 || h === 0 || rgba.length < w * h * 4) return '#ffffff';

  const x0 = Math.round(clamp(Math.floor(area.x), 0, w));
  const y0 = Math.round(clamp(Math.floor(area.y), 0, h));
  const x1 = Math.round(clamp(Math.ceil(area.x + area.width), 0, w));
  const y1 = Math.round(clamp(Math.ceil(area.y + area.height), 0, h));
  if (x1 <= x0 || y1 <= y0) return '#ffffff';

  let sumR = 0;
  let sumG = 0;
  let sumB = 0;
  let sumA = 0;

  const sample = (x: number, y: number) => {
    const i = (y * w + x) * 4;
    const r = rgba[i];
    const g = rgba[i + 1];
    const b = rgba[i + 2];
    const a = rgba[i + 3];
    if (r === undefined || g === undefined || b === undefined || a === undefined || a === 0) return;
    sumR += r * a;
    sumG += g * a;
    sumB += b * a;
    sumA += a;
  };

  const rx0 = Math.max(0, x0 - 1);
  const rx1 = Math.min(w - 1, x1);

  if (y0 - 1 >= 0) {
    for (let x = rx0; x <= rx1; x += 1) sample(x, y0 - 1);
  }
  if (y1 < h) {
    for (let x = rx0; x <= rx1; x += 1) sample(x, y1);
  }
  if (x0 - 1 >= 0) {
    for (let y = y0; y < y1; y += 1) sample(x0 - 1, y);
  }
  if (x1 < w) {
    for (let y = y0; y < y1; y += 1) sample(x1, y);
  }

  if (sumA === 0) return '#ffffff';
  return `#${toHexByte(sumR / sumA)}${toHexByte(sumG / sumA)}${toHexByte(sumB / sumA)}`;
}

function sanitizePresets(input: unknown): FramePreset[] {
  if (!Array.isArray(input)) return [];
  const seen = new Set<string>();
  const out: FramePreset[] = [];
  for (const entry of input) {
    if (out.length >= MAX_FRAME_PRESETS) break;
    if (!entry || typeof entry !== 'object') continue;
    const record = entry as Record<string, unknown>;
    if (typeof record.id !== 'string' || typeof record.name !== 'string') continue;
    const id = record.id.trim().slice(0, MAX_PRESET_ID_LENGTH);
    const name = record.name.trim().slice(0, MAX_PRESET_NAME_LENGTH);
    if (!id || !name || seen.has(id)) continue;
    if (!record.config || typeof record.config !== 'object') continue;
    seen.add(id);
    out.push({
      id,
      name,
      config: normalizeFrameConfig(record.config as Partial<Record<keyof FrameConfig, unknown>>),
    });
  }
  return out;
}

export function saveFramePresets(storage: StorageLike | null | undefined, presets: FramePreset[]): boolean {
  if (!storage) return false;
  try {
    const clean = sanitizePresets(presets);
    storage.setItem(FRAME_PRESETS_STORAGE_KEY, JSON.stringify(clean));
    return true;
  } catch {
    return false;
  }
}

export function loadFramePresets(storage: StorageLike | null | undefined): FramePreset[] {
  if (!storage) return [];
  try {
    const raw = storage.getItem(FRAME_PRESETS_STORAGE_KEY);
    if (!raw) return [];
    const parsed: unknown = JSON.parse(raw);
    return sanitizePresets(parsed);
  } catch {
    return [];
  }
}
