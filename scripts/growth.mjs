// Tells a memory leak from reserves that the system hands out in steps and does not take back at once.

/** One rendered part of a page takes 1024 KiB. Reserves came in steps of up to 20 MiB, even after 480 cycles. */
const RESIDENT_PER_CYCLE = 1024 / 4;
/** Every leak keeps at least one block. This finds one that is lost in every tenth cycle, however small. */
const BLOCKS_PER_CYCLE = 1 / 10;

const median = (values) => [...values].sort((a, b) => a - b)[Math.floor(values.length / 2)];

/**
 * The coarse check, for memory that `heap` cannot see. Samples in KiB, taken every `step` cycles. Compares the
 * third quarter with the last, because every program fills its reserves first.
 */
export function resident(samples, step) {
  const quarter = Math.floor(samples.length / 4);
  if (quarter < 3 || samples.some((value) => !Number.isFinite(value) || value <= 0)) throw Error('Missing resident memory sample');
  const last = median(samples.slice(-quarter));
  const before = median(samples.slice(-2 * quarter, -quarter));
  const perCycle = (last - before) / (quarter * step);
  return { perCycle, leaks: perCycle > RESIDENT_PER_CYCLE };
}

/** The number of memory blocks in use, from the output of the Mac program `heap`. */
export function blocks(output) {
  const count = Number(/^All zones: ([\d,]+) nodes/m.exec(output)?.[1].replaceAll(',', ''));
  if (!(count > 0)) throw Error('heap did not report the memory blocks in use');
  return count;
}

/** The exact check: blocks in use after the first cycles and after the last one. */
export function kept(before, after, cycles) {
  const perCycle = (after - before) / cycles;
  return { perCycle, leaks: !(perCycle <= BLOCKS_PER_CYCLE) };
}
