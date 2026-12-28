import { type Appearance } from './layout';
import type { Block } from './review';

/** The looks an unsaved copy can hold. An older window did not know the ones below, so its copy is silent about them. */
export const LOOKS = 2;
const added = ['strike', 'position', 'indent', 'before', 'after'] as const;

function fill(now: Appearance | undefined, first: Appearance | undefined): Appearance | undefined {
  const missing = added.filter((key) => first?.[key] !== undefined && now?.[key] === undefined);
  return missing.length ? { ...now, ...Object.fromEntries(missing.map((key) => [key, first![key]])) } : now;
}
const bare = (b?: Block) => !!b?.locked && !b.text && !b.table;
/** An older window also counted the bookmarks between paragraphs, as locked places without words. */
function renumber(blocks: Block[], file: readonly Block[]): Block[] | undefined {
  let extra = 0;
  const next = blocks.flatMap((b) => {
    if (b.source === undefined) return [b];
    if (bare(b) && !bare(file[b.source - extra])) {
      extra++;
      return [];
    }
    return [extra ? { ...b, source: b.source - extra } : b];
  });
  // What nobody could change has to be in the same place. Otherwise the numbers mean something else.
  const fits = next.every((b) => {
    const first = b.source === undefined ? undefined : file[b.source];
    return (
      b.source === undefined ||
      (first && (!b.locked || first.locked) && (!first.locked || first.text === b.text || first.before === b.text))
    );
  });
  return fits ? next : undefined;
}
/** Take them from the file again. Without this they would count as removed, and be lost with the next save. */
export function refill(old: Block[], file: readonly Block[]): Block[] | undefined {
  const blocks = renumber(old, file);
  if (!blocks) return;
  const paragraphs = new Map(file.filter((b) => b.source !== undefined).map((b) => [b.source, b]));
  const words = new Map(
    file.flatMap((b) => [...(b.runs ?? []), { origin: b.origin, format: b.format }]).map((r) => [r.origin, r.format]),
  );
  return blocks.map((b) => {
    const first = b.source === undefined ? undefined : paragraphs.get(b.source);
    const next = first ? { ...b, format: fill(b.format, first.format) } : b;
    // It did not know which list of the file a line belongs to either.
    if (next.list && first?.list?.id !== undefined && next.list.kind === first.list.kind && next.list.id === undefined)
      next.list = { ...next.list, id: first.list.id };
    if (!b.runs?.length) return next;
    return {
      ...next,
      runs: b.runs.map((r) => (r.origin === undefined ? r : { ...r, format: fill(r.format, words.get(r.origin)) })),
    };
  });
}
