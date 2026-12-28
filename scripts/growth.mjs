// Tells memory that is levelling off from memory that keeps growing.

/** One rendered part of a page takes 1024 KiB. A twentieth of it lost with every opening is still found. */
const PER_CYCLE = 1024 / 20;

const median = (values) => [...values].sort((a, b) => a - b)[Math.floor(values.length / 2)];

/**
 * Samples in KiB, taken every `step` cycles. The start is left out, because every program fills its reserves
 * first. Returns the growth per cycle between the third and the last quarter, and whether that is a leak.
 */
export function growth(samples, step) {
  const quarter = Math.floor(samples.length / 4);
  if (quarter < 3 || samples.some((value) => !Number.isFinite(value) || value <= 0)) throw Error('Missing resident memory sample');
  const last = median(samples.slice(-quarter));
  const before = median(samples.slice(-2 * quarter, -quarter));
  const perCycle = (last - before) / (quarter * step);
  return { perCycle, leaks: perCycle > PER_CYCLE };
}
