/** Offline private-data detection, safe redaction operation building and pixel verification. */
import type { Area } from '@/bindings/Area';
import type { ObscureMode } from '@/bindings/ObscureMode';
import type { Operation } from '@/bindings/Operation';

export type RedactKind = 'email' | 'card' | 'phone' | 'key';
export type RedactMode = 'solid' | 'blur' | 'pixelate';

/** Solid cover is always the default because blur and pixelate can sometimes be reversed. */
export const DEFAULT_REDACT_MODE: RedactMode = 'solid';
export const DEFAULT_REDACT_COLOUR = '#000000';

/** Generic labels only; never store or show matched secret values in labels or logs. */
export const REDACT_LABELS: Record<RedactKind, string> = {
  email: 'Email address',
  card: 'Card number',
  phone: 'Phone number',
  key: 'Key or token',
};

/** Coordinates are normalised 0..1 fractions of the image. Raw secret text is never stored. */
export interface RedactBox {
  id: string;
  kind: RedactKind;
  label: string;
  x: number;
  y: number;
  w: number;
  h: number;
  selected: boolean;
}

export interface RedactPatternMatch {
  kind: RedactKind;
  start: number;
  end: number;
  label: string;
}

const MAX_SCAN_TEXT = 200_000;
const EDGE_EPSILON = 1e-9;

const EMAIL_PATTERN = /\b[A-Z0-9._%+-]+@[A-Z0-9.-]+\.[A-Z]{2,24}\b/gi;
const CARD_PATTERN = /(?<![\d-])(?:\d[ -]?){12,18}\d(?![\d-])/g;
const PHONE_PATTERN =
  /(?<![\w-])(?:\+\d{1,3}[ \t.-]?)?(?:\(\d{2,5}\)[ \t.-]?\d{3,4}[ \t.-]?\d{3,4}|\d{2,5}[ \t.-]\d{3,4}[ \t.-]\d{3,4}|\d{4,5}[ \t.-]\d{6,7}|\+\d{7,15})(?![\w-])/g;

const KEY_PATTERNS: readonly RegExp[] = [
  /(?<![A-Za-z0-9_-])sk[-_](?:live|test|proj)?[-_]?[A-Za-z0-9_-]{16,}(?![A-Za-z0-9_-])/g,
  /(?<![A-Za-z0-9_-])pk_(?:live|test)_[A-Za-z0-9]{16,}(?![A-Za-z0-9_-])/g,
  /(?<![A-Za-z0-9_-])gh[pousr]_[A-Za-z0-9]{20,}(?![A-Za-z0-9_-])/g,
  /(?<![A-Za-z0-9_-])github_pat_[A-Za-z0-9_]{22,}(?![A-Za-z0-9_-])/g,
  /(?<![A-Za-z0-9_-])AIza[0-9A-Za-z_-]{30,}(?![A-Za-z0-9_-])/g,
  /(?<![A-Za-z0-9_-])AKIA[0-9A-Z]{16}(?![A-Za-z0-9_-])/g,
  /(?<![A-Za-z0-9_-])xox[baprs]-[0-9A-Za-z-]{10,}(?![A-Za-z0-9_-])/g,
  /(?<![A-Za-z0-9_-])glpat-[0-9A-Za-z_-]{20,}(?![A-Za-z0-9_-])/g,
  /(?<![A-Za-z0-9_-])hf_[A-Za-z0-9]{20,}(?![A-Za-z0-9_-])/g,
  /(?<![A-Za-z0-9_-])eyJ[A-Za-z0-9_-]{10,}\.eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}(?![A-Za-z0-9_-])/g,
  /(?<![A-Za-z0-9_-])Bearer[ \t]+[A-Za-z0-9._~+/=-]{20,}(?![A-Za-z0-9._~+/=-])/gi,
];

function clamp01(value: number): number {
  if (!Number.isFinite(value)) return 0;
  return Math.max(0, Math.min(1, value));
}

function normaliseArea(box: Pick<RedactBox, 'x' | 'y' | 'w' | 'h'>): Area | null {
  if (!Number.isFinite(box.x) || !Number.isFinite(box.y) || !Number.isFinite(box.w) || !Number.isFinite(box.h)) {
    return null;
  }
  if (box.w <= 0 || box.h <= 0) return null;
  const x0 = clamp01(box.x);
  const y0 = clamp01(box.y);
  const x1 = clamp01(box.x + box.w);
  const y1 = clamp01(box.y + box.h);
  const w = x1 - x0;
  const h = y1 - y0;
  if (w <= 0 || h <= 0) return null;
  return { x: x0, y: y0, w, h };
}

function overlaps(a: { start: number; end: number }, b: { start: number; end: number }): boolean {
  return a.start < b.end && b.start < a.end;
}

function addIfClear(out: RedactPatternMatch[], candidate: RedactPatternMatch): void {
  if (out.some((existing) => overlaps(existing, candidate))) return;
  out.push(candidate);
}

function isCardShapedSlice(text: string, start: number, end: number): boolean {
  let l = start;
  let r = end;
  while (l > 0 && /[\d -]/.test(text.charAt(l - 1))) l--;
  while (r < text.length && /[\d -]/.test(text.charAt(r))) r++;
  const slice = text
    .slice(l, r)
    .trim()
    .replace(/^-+|-+$/g, '');
  return /^(?:\d{4}([ -])\d{4}\1\d{4}\1\d{1,7}|\d{4}([ -])\d{6}\2\d{5}|\d{13,19})$/.test(slice);
}

/** Validates a numeric string with the Luhn check digit algorithm. */
export function luhnValid(digits: string): boolean {
  if (digits.length < 2 || !/^\d+$/.test(digits)) return false;
  let sum = 0;
  let shouldDouble = false;
  for (let i = digits.length - 1; i >= 0; i--) {
    let digit = digits.charCodeAt(i) - 48;
    if (shouldDouble) {
      digit *= 2;
      if (digit > 9) digit -= 9;
    }
    sum += digit;
    shouldDouble = !shouldDouble;
  }
  return sum % 10 === 0;
}

/**
 * Offline, deterministic scan for likely private details.
 * Returns positions and generic kind labels only — never the matched raw text.
 */
export function findPrivatePatterns(text: string): RedactPatternMatch[] {
  const input = text.length > MAX_SCAN_TEXT ? text.slice(0, MAX_SCAN_TEXT) : text;
  if (!input) return [];

  const matches: RedactPatternMatch[] = [];

  for (const pattern of KEY_PATTERNS) {
    pattern.lastIndex = 0;
    let m: RegExpExecArray | null;
    while ((m = pattern.exec(input)) !== null) {
      const start = m.index;
      const end = start + m[0].length;
      addIfClear(matches, { kind: 'key', start, end, label: REDACT_LABELS.key });
    }
  }

  EMAIL_PATTERN.lastIndex = 0;
  let emailMatch: RegExpExecArray | null;
  while ((emailMatch = EMAIL_PATTERN.exec(input)) !== null) {
    const start = emailMatch.index;
    const end = start + emailMatch[0].length;
    addIfClear(matches, { kind: 'email', start, end, label: REDACT_LABELS.email });
  }

  CARD_PATTERN.lastIndex = 0;
  let cardMatch: RegExpExecArray | null;
  while ((cardMatch = CARD_PATTERN.exec(input)) !== null) {
    const raw = cardMatch[0];
    const digits = raw.replace(/[ -]/g, '');
    if (digits.length < 13 || digits.length > 19) continue;
    if (/^0+$/.test(digits) || !luhnValid(digits)) continue;
    const start = cardMatch.index;
    const end = start + raw.length;
    addIfClear(matches, { kind: 'card', start, end, label: REDACT_LABELS.card });
  }

  PHONE_PATTERN.lastIndex = 0;
  let phoneMatch: RegExpExecArray | null;
  while ((phoneMatch = PHONE_PATTERN.exec(input)) !== null) {
    const raw = phoneMatch[0];
    const digits = raw.replace(/\D/g, '');
    if (digits.length < 7 || digits.length > 15) continue;
    const start = phoneMatch.index;
    const end = start + raw.length;
    if (!raw.startsWith('+') && isCardShapedSlice(input, start, end)) continue;
    addIfClear(matches, { kind: 'phone', start, end, label: REDACT_LABELS.phone });
  }

  return matches.sort((a, b) => a.start - b.start || a.end - b.end);
}

/** Builds an `obscure` operation for selected boxes only, defaulting to solid opaque cover. */
export function toObscureOperation(boxes: RedactBox[], mode: RedactMode = DEFAULT_REDACT_MODE): Operation | null {
  const areas: Area[] = [];
  for (const box of boxes) {
    if (!box.selected) continue;
    const area = normaliseArea(box);
    if (area) areas.push(area);
  }
  if (!areas.length) return null;
  const obscureMode: ObscureMode = mode === 'solid' ? 'opaque' : mode;
  if (obscureMode === 'opaque') {
    return { op: 'obscure', areas, mode: obscureMode, colour: DEFAULT_REDACT_COLOUR };
  }
  return { op: 'obscure', areas, mode: obscureMode };
}

/** Shows the one-time notice while the original stays in the private library with hidden parts. */
export function shouldShowOriginalNotice(dismissed: boolean, hasHidden: boolean): boolean {
  return !dismissed && hasHidden;
}

/**
 * Checks every RGBA pixel inside a normalised box matches the expected solid RGB colour
 * with full opacity (alpha 255), so no original pixel can leak through.
 */
export function verifyCoveredPixels(
  rgba: Uint8Array | Uint8ClampedArray,
  width: number,
  height: number,
  box: { x: number; y: number; w: number; h: number },
  expectedRgb: [number, number, number],
): boolean {
  if (!Number.isInteger(width) || !Number.isInteger(height) || width <= 0 || height <= 0) return false;
  if (rgba.length < width * height * 4) return false;
  if (!Number.isFinite(box.x) || !Number.isFinite(box.y) || !Number.isFinite(box.w) || !Number.isFinite(box.h)) {
    return false;
  }
  if (box.w <= 0 || box.h <= 0) return false;

  const x0 = Math.max(0, Math.min(width, Math.floor(clamp01(box.x) * width + EDGE_EPSILON)));
  const y0 = Math.max(0, Math.min(height, Math.floor(clamp01(box.y) * height + EDGE_EPSILON)));
  const x1 = Math.max(0, Math.min(width, Math.ceil(clamp01(box.x + box.w) * width - EDGE_EPSILON)));
  const y1 = Math.max(0, Math.min(height, Math.ceil(clamp01(box.y + box.h) * height - EDGE_EPSILON)));
  if (x1 <= x0 || y1 <= y0) return false;

  const [r, g, b] = expectedRgb;
  for (let py = y0; py < y1; py++) {
    const row = py * width * 4;
    for (let px = x0; px < x1; px++) {
      const idx = row + px * 4;
      if (rgba[idx] !== r || rgba[idx + 1] !== g || rgba[idx + 2] !== b || rgba[idx + 3] !== 255) {
        return false;
      }
    }
  }
  return true;
}
