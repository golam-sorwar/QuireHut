import { AUTO_CLOSE_MS, type CardCorner } from '../card/card';

export type CaptureFormat = 'png' | 'jpeg' | 'webp';
export type FolderErrorCode = 'missing' | 'full' | 'denied' | 'none';
export type FolderStatus = 'none' | 'ok' | 'missing' | 'full' | 'denied';

export interface CaptureAfterSettings {
  copy: boolean;
  showCard: boolean;
  openMarks: boolean;
  saveToFolder: boolean;
  /** Opaque flag only. Never store or expose a file path here. */
  folderChosen: boolean;
  /** Short display name only (for example, "Screenshots"), never a full path. */
  folderLabel: string;
  format: CaptureFormat;
  namePattern: string;
  cardCorner: CardCorner;
  cardSeconds: number;
}

export interface CaptureNameContext {
  date: Date;
  kind: string;
  number: number;
  format: CaptureFormat;
}

export const MIN_CARD_SECONDS = 2;
export const MAX_CARD_SECONDS = 30;
export const DEFAULT_CARD_SECONDS = AUTO_CLOSE_MS / 1000;
export const DEFAULT_NAME_PATTERN = 'capture-{date}-{time}';
export const MAX_NAME_STEM_LENGTH = 120;
export const MAX_FOLDER_LABEL_LENGTH = 80;

export const CAPTURE_NAME_TOKENS = ['{date}', '{time}', '{kind}', '{number}'] as const;

export const CAPTURE_FORMATS: readonly { value: CaptureFormat; label: string }[] = [
  { value: 'png', label: 'PNG' },
  { value: 'jpeg', label: 'JPEG' },
  { value: 'webp', label: 'WebP' },
];

export const CARD_CORNERS: readonly { value: CardCorner; label: string }[] = [
  { value: 'top-left', label: 'Top left' },
  { value: 'top-right', label: 'Top right' },
  { value: 'bottom-left', label: 'Bottom left' },
  { value: 'bottom-right', label: 'Bottom right' },
];

/** Deterministic sample date used for live filename previews (2026-04-15 14:05:09 local time). */
export const SAMPLE_CAPTURE_DATE = new Date(2026, 3, 15, 14, 5, 9);

export const DEFAULT_AFTER_CAPTURE: CaptureAfterSettings = {
  copy: true,
  showCard: true,
  openMarks: false,
  saveToFolder: false,
  folderChosen: false,
  folderLabel: '',
  format: 'png',
  namePattern: DEFAULT_NAME_PATTERN,
  cardCorner: 'bottom-right',
  cardSeconds: DEFAULT_CARD_SECONDS,
};

const VALID_FORMATS = new Set<string>(['png', 'jpeg', 'webp']);
const VALID_CORNERS = new Set<string>(['top-left', 'top-right', 'bottom-left', 'bottom-right']);
const FORBIDDEN_FILE_CHARS = /[<>:"/\\|?*]/g;
const WINDOWS_RESERVED_NAME = /^(con|prn|aux|nul|com[1-9]|lpt[1-9])(\..*)?$/i;
const WINDOWS_DRIVE_PREFIX = /^[a-zA-Z]:/;
const FALLBACK_STEM = 'capture';

function stripControlChars(value: string): string {
  let out = '';
  for (let i = 0; i < value.length; i++) {
    const code = value.charCodeAt(i);
    if (code >= 0x20 && code !== 0x7f) out += value.charAt(i);
  }
  return out;
}

function pad2(value: number): string {
  return String(value).padStart(2, '0');
}

function pad3(value: number): string {
  return String(value).padStart(3, '0');
}

function truncateCodePoints(value: string, maxLength: number): string {
  if (maxLength <= 0) return '';
  if (value.length <= maxLength) return value;
  return Array.from(value).slice(0, maxLength).join('');
}

function trimTrailingDotsAndSpaces(value: string): string {
  let end = value.length;
  while (end > 0) {
    const ch = value[end - 1];
    if (ch === '.' || ch === ' ') {
      end--;
    } else {
      break;
    }
  }
  return value.slice(0, end);
}

/** Ensures a display label never carries a full filesystem path or control characters. */
function sanitiseFolderLabel(value: unknown): string {
  if (typeof value !== 'string') return '';
  const clean = stripControlChars(value).trim();
  if (!clean) return '';
  if (clean.includes('/') || clean.includes('\\') || WINDOWS_DRIVE_PREFIX.test(clean)) return '';
  return truncateCodePoints(clean, MAX_FOLDER_LABEL_LENGTH);
}

/** Clamps card auto-close duration to the supported 2–30 second range. */
export function clampCardSeconds(value: unknown): number {
  const num = typeof value === 'number' ? value : Number(value);
  if (!Number.isFinite(num)) return DEFAULT_CARD_SECONDS;
  return Math.min(MAX_CARD_SECONDS, Math.max(MIN_CARD_SECONDS, Math.round(num)));
}

/** Returns a supported capture format, defaulting to PNG. */
export function normaliseFormat(value: unknown): CaptureFormat {
  return typeof value === 'string' && VALID_FORMATS.has(value) ? (value as CaptureFormat) : DEFAULT_AFTER_CAPTURE.format;
}

/** Returns a supported card corner, defaulting to bottom-right. */
export function normaliseCardCorner(value: unknown): CardCorner {
  return typeof value === 'string' && VALID_CORNERS.has(value) ? (value as CardCorner) : DEFAULT_AFTER_CAPTURE.cardCorner;
}

/** File extension including the leading dot for a capture format. */
export function extensionForFormat(format: CaptureFormat): '.png' | '.jpg' | '.webp' {
  if (format === 'jpeg') return '.jpg';
  if (format === 'webp') return '.webp';
  return '.png';
}

/**
 * Cleans a filename stem so it is safe on macOS, Windows, and Linux.
 * Never adds application branding to the output.
 */
export function sanitizeFileName(name: string): string {
  let clean = stripControlChars(name).replace(FORBIDDEN_FILE_CHARS, '');
  clean = clean.replace(/^\s+/, '');
  clean = trimTrailingDotsAndSpaces(clean);

  // Reject stems made solely of dots such as "." or "..".
  if (!clean || /^\.+$/.test(clean)) {
    return FALLBACK_STEM;
  }

  if (WINDOWS_RESERVED_NAME.test(clean)) {
    clean = `_${clean}`;
  }

  clean = trimTrailingDotsAndSpaces(truncateCodePoints(clean, MAX_NAME_STEM_LENGTH));
  if (!clean || /^\.+$/.test(clean)) {
    return FALLBACK_STEM;
  }
  return clean;
}

/** Cleans a pattern string for live editing without collapsing trailing spaces while typing. */
export function cleanNamePatternInput(pattern: string): string {
  return truncateCodePoints(stripControlChars(pattern), MAX_NAME_STEM_LENGTH);
}

/** Normalises untrusted or partial after-capture settings into safe defaults. */
export function normaliseAfterSettings(raw: Partial<CaptureAfterSettings> | null | undefined): CaptureAfterSettings {
  const input = raw && typeof raw === 'object' ? raw : {};
  const rawPattern = typeof input.namePattern === 'string' ? stripControlChars(input.namePattern).trim() : '';
  const namePattern = rawPattern ? truncateCodePoints(rawPattern, MAX_NAME_STEM_LENGTH) : DEFAULT_NAME_PATTERN;

  return {
    copy: typeof input.copy === 'boolean' ? input.copy : DEFAULT_AFTER_CAPTURE.copy,
    showCard: typeof input.showCard === 'boolean' ? input.showCard : DEFAULT_AFTER_CAPTURE.showCard,
    openMarks: typeof input.openMarks === 'boolean' ? input.openMarks : DEFAULT_AFTER_CAPTURE.openMarks,
    saveToFolder: typeof input.saveToFolder === 'boolean' ? input.saveToFolder : DEFAULT_AFTER_CAPTURE.saveToFolder,
    folderChosen: typeof input.folderChosen === 'boolean' ? input.folderChosen : DEFAULT_AFTER_CAPTURE.folderChosen,
    folderLabel: sanitiseFolderLabel(input.folderLabel),
    format: normaliseFormat(input.format),
    namePattern,
    cardCorner: normaliseCardCorner(input.cardCorner),
    cardSeconds: clampCardSeconds(input.cardSeconds),
  };
}

/**
 * Formats a capture filename from pattern tokens, sanitises it across operating systems,
 * appends the format extension, and avoids overwriting names in `existingNames`.
 */
export function formatCaptureFileName(
  pattern: string,
  context: CaptureNameContext,
  existingNames?: ReadonlySet<string> | readonly string[],
): string {
  const date = context.date instanceof Date && Number.isFinite(context.date.getTime()) ? context.date : SAMPLE_CAPTURE_DATE;
  const dateToken = `${date.getFullYear()}-${pad2(date.getMonth() + 1)}-${pad2(date.getDate())}`;
  const timeToken = `${pad2(date.getHours())}-${pad2(date.getMinutes())}-${pad2(date.getSeconds())}`;
  const kindToken =
    trimTrailingDotsAndSpaces(
      stripControlChars(context.kind || 'capture')
        .toLowerCase()
        .replace(FORBIDDEN_FILE_CHARS, '')
        .replace(/^\s+/, ''),
    ) || FALLBACK_STEM;
  const rawNumber = Number.isFinite(context.number) ? Math.max(1, Math.floor(context.number)) : 1;
  const numberToken = pad3(rawNumber);

  const template = stripControlChars(pattern).trim() || DEFAULT_NAME_PATTERN;
  const replaced = template
    .replaceAll('{date}', dateToken)
    .replaceAll('{time}', timeToken)
    .replaceAll('{kind}', kindToken)
    .replaceAll('{number}', numberToken);

  const stem = sanitizeFileName(replaced);
  const ext = extensionForFormat(normaliseFormat(context.format));
  const taken = new Set<string>();
  if (existingNames) {
    for (const existing of existingNames) {
      taken.add(existing.toLowerCase());
    }
  }

  let candidate = `${stem}${ext}`;
  if (!taken.has(candidate.toLowerCase())) {
    return candidate;
  }

  let counter = 2;
  while (taken.has(candidate.toLowerCase())) {
    const suffix = ` (${counter})`;
    const maxBase = Math.max(1, MAX_NAME_STEM_LENGTH - suffix.length);
    const base = trimTrailingDotsAndSpaces(truncateCodePoints(stem, maxBase)) || FALLBACK_STEM;
    candidate = `${base}${suffix}${ext}`;
    counter++;
  }
  return candidate;
}

/** Builds a deterministic example filename for live settings previews. */
export function liveNameExample(
  pattern: string,
  format: CaptureFormat,
  kind: string = 'screenshot',
  date: Date = SAMPLE_CAPTURE_DATE,
): string {
  return formatCaptureFileName(pattern, { date, kind, number: 1, format });
}

/** Calm, plain-language explanation and next step for folder saving problems. */
export function describeFolderError(code: FolderErrorCode): string {
  switch (code) {
    case 'missing':
      return 'This folder could not be found. It may have been moved or disconnected. Choose another folder or turn off automatic saving.';
    case 'full':
      return 'This folder does not have enough free space. Free up space or choose another folder.';
    case 'denied':
      return 'This app does not have permission to save to this folder. Choose another folder or check its permissions.';
    case 'none':
      return '';
  }
}
