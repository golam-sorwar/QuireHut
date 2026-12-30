/** Pure format choices, size estimates, progress text and validation for Studio export. No DOM or native imports. */

export type ExportChoice = 'copy' | 'mp4' | 'webm' | 'gif';
export type ExportQuality = 'small' | 'balanced' | 'best';
export type ExportErrorCode = 'cancelled' | 'full' | 'exists' | 'failed';

export interface ExportOptions {
  choice: ExportChoice;
  quality: ExportQuality;
}

export interface ExportChoiceInfo {
  id: ExportChoice;
  label: string;
  detail: string;
}

export interface ExportQualityInfo {
  id: ExportQuality;
  label: string;
  detail: string;
}

/** Save without changes is always first so the original recording can be kept untouched. */
export const EXPORT_CHOICES: readonly ExportChoiceInfo[] = [
  {
    id: 'copy',
    label: 'Save without changes',
    detail: 'Copies the original recording without re-encoding.',
  },
  {
    id: 'mp4',
    label: 'MP4',
    detail: 'Works on almost every device and player.',
  },
  {
    id: 'webm',
    label: 'WebM',
    detail: 'Compact format for browsers and the web.',
  },
  {
    id: 'gif',
    label: 'GIF',
    detail: 'Silent looping clip for quick previews.',
  },
];

export const EXPORT_QUALITIES: readonly ExportQualityInfo[] = [
  {
    id: 'small',
    label: 'Small',
    detail: 'Smallest file for sharing.',
  },
  {
    id: 'balanced',
    label: 'Balanced',
    detail: 'Clear picture and moderate size.',
  },
  {
    id: 'best',
    label: 'Best',
    detail: 'Sharpest picture and larger file.',
  },
];

const REFERENCE_PIXELS = 1920 * 1080;
const MIN_PIXEL_SCALE = 0.05;
const MAX_PIXEL_SCALE = 16;

const BALANCED_BITS_PER_SECOND: Record<Exclude<ExportChoice, 'copy'>, number> = {
  mp4: 4_000_000,
  webm: 3_000_000,
  gif: 12_000_000,
};

const QUALITY_SCALE: Record<ExportQuality, number> = {
  small: 0.55,
  balanced: 1,
  best: 1.85,
};

function positiveFinite(value: number): number {
  return Number.isFinite(value) && value > 0 ? value : 0;
}

/** Estimates output size in bytes from clip duration, frame size and chosen export settings. */
export function estimateExportBytes(
  durationMs: number,
  width: number,
  height: number,
  options: ExportOptions,
  sourceBytes?: number,
): number {
  if (options.choice === 'copy') {
    return sourceBytes !== undefined ? Math.round(positiveFinite(sourceBytes)) : 0;
  }
  const safeDurationMs = positiveFinite(durationMs);
  const safeWidth = positiveFinite(width);
  const safeHeight = positiveFinite(height);
  if (safeDurationMs === 0 || safeWidth === 0 || safeHeight === 0) return 0;

  const pixels = safeWidth * safeHeight;
  const pixelScale = Math.max(MIN_PIXEL_SCALE, Math.min(MAX_PIXEL_SCALE, pixels / REFERENCE_PIXELS));
  const seconds = safeDurationMs / 1000;
  const bitsPerSecond = BALANCED_BITS_PER_SECOND[options.choice] * QUALITY_SCALE[options.quality];
  return Math.max(1, Math.round((bitsPerSecond * pixelScale * seconds) / 8));
}

/** Formats remaining export time in calm plain words. */
export function formatEta(remainingMs: number): string {
  if (!Number.isFinite(remainingMs) || remainingMs < 0) return 'Calculating time left';
  if (remainingMs < 1000) return 'Less than a second left';

  const totalSeconds = Math.ceil(remainingMs / 1000);
  if (totalSeconds < 60) return `About ${totalSeconds} s left`;

  if (totalSeconds < 3600) {
    const minutes = Math.floor(totalSeconds / 60);
    const seconds = totalSeconds % 60;
    return seconds === 0 ? `About ${minutes} min left` : `About ${minutes} min ${seconds} s left`;
  }

  const hours = Math.floor(totalSeconds / 3600);
  const minutes = Math.round((totalSeconds % 3600) / 60);
  if (minutes === 60) return `About ${hours + 1} h left`;
  return minutes === 0 ? `About ${hours} h left` : `About ${hours} h ${minutes} min left`;
}

/** Explains an export outcome in plain words without exposing paths or technical codes. */
export function describeExportError(code: ExportErrorCode): string {
  switch (code) {
    case 'cancelled':
      return 'Export cancelled. Your recording is unchanged.';
    case 'full':
      return 'Not enough free space to save this export. Free some space and try again.';
    case 'exists':
      return 'A file with this name already exists. Choose a different name and try again.';
    case 'failed':
      return 'Could not finish the export. Your recording is unchanged. Try again or pick Save without changes.';
  }
}

/** True when an export can begin for the current recording state. */
export function canStartExport(state: { exporting: boolean; durationMs: number }): boolean {
  return !state.exporting && Number.isFinite(state.durationMs) && state.durationMs > 0;
}
