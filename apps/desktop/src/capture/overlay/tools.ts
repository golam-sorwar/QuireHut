/** Pure helpers for text previews, QR code results, colour sampling and ruler measurement. */
import { pixelHex } from './controls';

export type ColourFormat = 'hex' | 'rgb' | 'hsl';

export const MAX_RECENT_COLOURS = 10;

export interface HslColour {
  h: number;
  s: number;
  l: number;
}

export interface RulerMeasurement {
  dx: number;
  dy: number;
  length: number;
  label: string;
}

export interface QrResult {
  content: string;
  isLink: boolean;
  autoOpen: false;
  warning: string;
}

const LINK_WARNING = 'This QR code holds a link. It was not opened. Choose Copy if you trust it.';

const SLASH_SCHEME_RE = /^[a-zA-Z][a-zA-Z0-9+.-]*:\/\//;
const KNOWN_SCHEME_RE = /^(?:mailto|tel|sms|smsto|javascript|data|vbscript|file|geo|otpauth|upi|bitcoin|blob):[^\s]+/i;
const WWW_LINK_RE = /^www\.[^\s.]+\.[^\s]+/i;

function finiteOr(value: number, fallback = 0): number {
  return Number.isFinite(value) ? value : fallback;
}

function clamp(value: number, min: number, max: number): number {
  return Math.min(Math.max(value, min), max);
}

function clampByte(value: number): number {
  return clamp(Math.round(finiteOr(value)), 0, 255);
}

function roundOneDecimal(value: number): number {
  const rounded = Math.round(value * 10) / 10;
  return rounded === 0 ? 0 : rounded;
}

function formatPxValue(value: number): string {
  return Number.isInteger(value) ? String(value) : value.toFixed(1);
}

/** Formats RGB channel values as uppercase `#RRGGBB`. */
export function rgbToHex(r: number, g: number, b: number): string {
  return pixelHex(r, g, b);
}

/** Converts RGB channel values (0..255) to rounded integer HSL (`h` 0..359, `s`/`l` 0..100). */
export function rgbToHsl(r: number, g: number, b: number): HslColour {
  const rn = clampByte(r) / 255;
  const gn = clampByte(g) / 255;
  const bn = clampByte(b) / 255;

  const max = Math.max(rn, gn, bn);
  const min = Math.min(rn, gn, bn);
  const delta = max - min;
  const light = (max + min) / 2;

  if (delta === 0) {
    return { h: 0, s: 0, l: Math.round(light * 100) };
  }

  const sat = light > 0.5 ? delta / (2 - max - min) : delta / (max + min);

  let hue = 0;
  if (max === rn) {
    hue = ((gn - bn) / delta + (gn < bn ? 6 : 0)) * 60;
  } else if (max === gn) {
    hue = ((bn - rn) / delta + 2) * 60;
  } else {
    hue = ((rn - gn) / delta + 4) * 60;
  }

  const roundedHue = Math.round(hue) % 360;
  return {
    h: roundedHue,
    s: Math.round(sat * 100),
    l: Math.round(light * 100),
  };
}

/** Formats an RGB tuple as `#RRGGBB`, `rgb(r, g, b)` or `hsl(h, s%, l%)`. */
export function formatColour(rgb: readonly [number, number, number], format: ColourFormat): string {
  const r = clampByte(rgb[0]);
  const g = clampByte(rgb[1]);
  const b = clampByte(rgb[2]);
  if (format === 'rgb') return `rgb(${r}, ${g}, ${b})`;
  if (format === 'hsl') {
    const hsl = rgbToHsl(r, g, b);
    return `hsl(${hsl.h}, ${hsl.s}%, ${hsl.l}%)`;
  }
  return rgbToHex(r, g, b);
}

/** Reads an RGB pixel from an RGBA buffer, clamping coordinates safely to the image bounds. */
export function sampleEdgeColour(
  rgba: Uint8Array | Uint8ClampedArray,
  width: number,
  height: number,
  x: number,
  y: number,
): [number, number, number] {
  const safeW = Number.isFinite(width) ? Math.floor(width) : 0;
  const safeH = Number.isFinite(height) ? Math.floor(height) : 0;
  if (safeW <= 0 || safeH <= 0 || rgba.length < safeW * safeH * 4) {
    return [0, 0, 0];
  }

  const sx = clamp(Math.round(finiteOr(x)), 0, safeW - 1);
  const sy = clamp(Math.round(finiteOr(y)), 0, safeH - 1);
  const offset = (sy * safeW + sx) * 4;
  return [rgba[offset] ?? 0, rgba[offset + 1] ?? 0, rgba[offset + 2] ?? 0];
}

/** Moves a colour to the front of recent history, deduplicating case-insensitively and capping length. */
export function pushRecentColour(list: readonly string[], hex: string, max = MAX_RECENT_COLOURS): string[] {
  const limit = Number.isFinite(max) ? Math.floor(max) : MAX_RECENT_COLOURS;
  if (limit <= 0) return [];

  const normalized = hex.trim().toUpperCase();
  const seen = new Set<string>();
  const next: string[] = [];

  if (normalized.length > 0) {
    seen.add(normalized);
    next.push(normalized);
  }

  for (const item of list) {
    if (next.length >= limit) break;
    const trimmed = item.trim();
    if (trimmed.length === 0) continue;
    const key = trimmed.toUpperCase();
    if (seen.has(key)) continue;
    seen.add(key);
    next.push(key);
  }

  return next;
}

/** Measures the distance between two CSS-pixel points in real physical pixels. */
export function measureRuler(x0: number, y0: number, x1: number, y1: number, scale = 1): RulerMeasurement {
  const factor = Number.isFinite(scale) && scale > 0 ? scale : 1;
  const rawDx = (finiteOr(x1) - finiteOr(x0)) * factor;
  const rawDy = (finiteOr(y1) - finiteOr(y0)) * factor;
  const dx = roundOneDecimal(rawDx);
  const dy = roundOneDecimal(rawDy);
  const length = roundOneDecimal(Math.hypot(rawDx, rawDy));
  const label =
    dx === 0 || dy === 0
      ? `${formatPxValue(length)} px`
      : `${formatPxValue(length)} px (${formatPxValue(Math.abs(dx))} × ${formatPxValue(Math.abs(dy))})`;

  return { dx, dy, length, label };
}

/** Collapses whitespace and trims text into a short single-line snippet, appending `…` when truncated. */
export function previewTextSnippet(text: string, maxLen = 60): string {
  const limit = Number.isFinite(maxLen) ? Math.floor(maxLen) : 60;
  if (limit <= 0) return '';

  const collapsed = text.replace(/\s+/g, ' ').trim();
  if (collapsed.length <= limit) return collapsed;
  if (limit === 1) return '…';

  const budget = limit - 1;
  let cut = collapsed.slice(0, budget);
  const nextChar = collapsed[budget];
  if (nextChar !== undefined && nextChar !== ' ') {
    const lastSpace = cut.lastIndexOf(' ');
    if (lastSpace > 0) {
      cut = cut.slice(0, lastSpace);
    }
  }
  return `${cut.trimEnd()}…`;
}

function looksLikeLink(value: string): boolean {
  // Strip control characters before testing so obfuscated schemes cannot slip past detection.
  let cleaned = '';
  for (let i = 0; i < value.length; i += 1) {
    const code = value.charCodeAt(i);
    if (code > 0x1f && code !== 0x7f) {
      cleaned += value[i];
    }
  }
  const candidate = cleaned.trim();
  if (candidate.length === 0) return false;
  return SLASH_SCHEME_RE.test(candidate) || KNOWN_SCHEME_RE.test(candidate) || WWW_LINK_RE.test(candidate);
}

/** Formats decoded QR text safely without ever opening links automatically. */
export function formatQrResult(raw: string): QrResult {
  const content = raw.trim();
  const isLink = looksLikeLink(content);
  return {
    content,
    isLink,
    autoOpen: false,
    warning: isLink ? LINK_WARNING : '',
  };
}
