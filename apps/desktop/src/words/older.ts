import { type Appearance } from './layout';
import type { Block } from './review';

/** The looks an unsaved copy can hold. An older window did not know the ones below, so its copy is silent about them. */
export const LOOKS = 2;
const added = ['strike', 'position', 'indent', 'before', 'after'] as const;

function fill(now: Appearance | undefined, first: Appearance | undefined): Appearance | undefined {
  const missing = added.filter((key) => first?.[key] !== undefined && now?.[key] === undefined);
  return missing.length ? { ...now, ...Object.fromEntries(missing.map((key) => [key, first![key]])) } : now;
}
/** Take them from the file again. Without this they would count as removed, and be lost with the next save. */
export function refill(blocks: Block[], file: readonly Block[]): Block[] {
  const paragraphs = new Map(file.filter((b) => b.source !== undefined).map((b) => [b.source, b]));
  const words = new Map(
    file.flatMap((b) => [...(b.runs ?? []), { origin: b.origin, format: b.format }]).map((r) => [r.origin, r.format]),
  );
  return blocks.map((b) => {
    const first = b.source === undefined ? undefined : paragraphs.get(b.source);
    const next = first ? { ...b, format: fill(b.format, first.format) } : b;
    if (!b.runs?.length) return next;
    return {
      ...next,
      runs: b.runs.map((r) => (r.origin === undefined ? r : { ...r, format: fill(r.format, words.get(r.origin)) })),
    };
  });
}
