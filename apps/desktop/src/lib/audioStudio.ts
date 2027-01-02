import type { Values } from './tools';

/** These settings have one owner in both studios. Speed belongs to the video transport when editing a movie. */
export const audioControlKeys = new Set([
  'normalize',
  'denoise',
  'loudness',
  'gainDb',
  'limitPeaks',
  'noiseReduction',
  'fadeIn',
  'fadeOut',
  'silences',
  'channelMode',
  'audioKbps',
  'channels',
  'sampleRate',
]);

export const treatments = [
  { label: 'Speech', loudness: -16, denoise: true, hint: 'Reduce steady noise and aim for −16 LUFS.' },
  { label: 'Streaming', loudness: -14, denoise: false, hint: 'Keep background sound and aim for −14 LUFS.' },
  { label: 'Broadcast', loudness: -23, denoise: false, hint: 'Keep background sound and aim for −23 LUFS.' },
] as const;

/** A single model edit. Leave the user's file, selection, fades, routing and export settings alone. */
export function treatment(values: Values, option?: (typeof treatments)[number]): Values {
  return {
    ...values,
    normalize: !!option,
    loudness: option?.loudness ?? -16,
    denoise: !!option?.denoise,
    noiseReduction: option?.denoise ? 12 : null,
    gainDb: null,
    limitPeaks: false,
  };
}

export interface SampleLevels {
  /** Linear sample peaks, 20 per second, plus the whole excerpt's RMS. */
  blocks: number[];
  rms: number;
}

export function sampleLevels(raw: unknown): SampleLevels | null {
  const valid = (v: unknown) => typeof v === 'number' && v >= 0 && v <= 1;
  const levels = raw as SampleLevels | null;
  if (
    !levels ||
    !valid(levels.rms) ||
    !Array.isArray(levels.blocks) ||
    levels.blocks.length < 1 ||
    levels.blocks.length > 100 ||
    !levels.blocks.every(valid)
  )
    return null;
  return levels;
}

/** Attenuate only the louder side. A silent sample has no useful match. */
export function matchLevels(a: number, b: number): [number, number] | null {
  const target = Math.min(a, b);
  return target > 0 ? [target / a, target / b] : null;
}

export function decibels(peak: number) {
  return peak > 0 ? (20 * Math.log10(peak)).toFixed(1).replace('-0.0', '0.0') + ' dBFS' : 'Silent';
}

/** The A/B reference keeps the same playback speed, time window and skipped intervals.
 * Everything else, including gain, silencing, channel mapping and tags, stays off. */
export function referenceSettings(settings: Record<string, unknown>, at: number) {
  const timing = Object.fromEntries(
    ['start', 'duration', 'cuts', 'speed'].flatMap((key) => (settings[key] === undefined ? [] : [[key, settings[key]]])),
  );
  return { ...timing, preview: 5, previewAt: at, stripMetadata: true, bits: 16 };
}
