import type { Studio } from './studio';

/** Sample at most 16K pixels directly from the decoded preview. Ignore transparent padding. */
export function histogram(pixels: Uint8ClampedArray | Uint8Array) {
  const bins = new Array<number>(64).fill(0);
  const step = 4 * Math.max(1, Math.ceil(pixels.length / 65536));
  for (let i = 0; i + 3 < pixels.length; i += step) {
    if (pixels[i + 3]! < 128) continue;
    const bin = (54 * pixels[i]! + 183 * pixels[i + 1]! + 19 * pixels[i + 2]!) >> 10;
    bins[bin] = bins[bin]! + 1;
  }
  return bins;
}
const clamp = (v: number, max: number) => Math.min(max, Math.max(-max, v));
type Tone = Pick<Studio['adjust'], 'exposure' | 'contrast' | 'vibrance'>;
export function suggestion(bins: number[], settings: Tone) {
  const count = bins.reduce((a, b) => a + b, 0);
  if (!count) return null;
  const percentile = (fraction: number) => {
    let n = 0;
    return bins.findIndex((b) => (n += b) >= count * fraction) * 4 + 2;
  };
  const spread = percentile(0.95) - percentile(0.05);
  const change = {
    exposure: clamp(Math.log2(118 / percentile(0.5)) * 0.65, 0.85),
    contrast: Math.round(Math.max(0, (200 - spread) * 0.12)),
    vibrance: 10,
  };
  const { exposure, contrast, vibrance } = settings;
  return (amount: number): Tone => ({
    exposure: clamp(Math.round((exposure + (change.exposure * amount) / 100) * 100) / 100, 3),
    contrast: clamp(contrast + Math.round((change.contrast * amount) / 100), 100),
    vibrance: clamp(vibrance + Math.round((change.vibrance * amount) / 100), 100),
  });
}
