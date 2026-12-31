import { type Appearance } from './layout';
import type { Block, Visuals } from './review';

/** The looks an unsaved copy can hold. An older window did not know the ones below, so its copy is silent about them. */
export const LOOKS = 5;
type Name = keyof Appearance;
/** What each number brought. */
const added: Record<number, readonly Name[]> = { 2: ['strike', 'position', 'indent', 'before', 'after'], 3: ['right', 'first'] };
const unknown = (looks: number) => Object.entries(added).flatMap(([n, names]) => (Number(n) > looks ? names : []));

function fill(now: Appearance | undefined, first: Appearance | undefined, names: readonly Name[]): Appearance | undefined {
  const missing = names.filter((key) => first?.[key] !== undefined && now?.[key] === undefined);
  return missing.length ? { ...now, ...Object.fromEntries(missing.map((key) => [key, first![key]])) } : now;
}
const bare = (b?: Block) => !!b?.locked && !b.text && !b.table;
/** Until now a picture of the file was a locked place without words too. */
const pictured = (b?: Block) => !!b?.picture?.original;
/** An older window also counted the bookmarks between paragraphs, as locked places without words. */
function renumber(blocks: Block[], file: readonly Block[]): Block[] | undefined {
  let extra = 0;
  const next = blocks.flatMap((b) => {
    if (b.source === undefined) return [b];
    const first = file[b.source - extra];
    if (bare(b) && !bare(first) && !pictured(first)) {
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
      (bare(b) && pictured(first)) ||
      (first && (!b.locked || first.locked) && (!first.locked || first.text === b.text || first.before === b.text))
    );
  });
  return fits ? next : undefined;
}
/** Take them from the file again. Without this they would count as removed, and be lost with the next save. */
export function refill(old: Block[], file: readonly Block[], looks = 1, styles?: Visuals): Block[] | undefined {
  const names = unknown(looks);
  const blocks = renumber(old, file);
  if (!blocks) return;
  const paragraphs = new Map(file.filter((b) => b.source !== undefined).map((b) => [b.source, b]));
  const words = new Map(
    file.flatMap((b) => [...(b.runs ?? []), { origin: b.origin, format: b.format }]).map((r) => [r.origin, r.format]),
  );
  return blocks.map((b) => {
    const first = b.source === undefined ? undefined : paragraphs.get(b.source);
    if (bare(b) && first && pictured(first)) return { ...b, locked: false, picture: first.picture! };
    let next = first ? { ...b, format: fill(b.format, first.format, names) } : b;
    // An old draft stored fixed heights as if they were multiples. A different number was an intentional edit.
    const source = b.source ?? b.like;
    if (
      looks < 4 &&
      source !== undefined &&
      next.format?.spacing &&
      next.format.spacing === styles?.blocks?.[source]?.lineTwips
    ) {
      const format = { ...next.format };
      delete format.spacing;
      next = { ...next, format: Object.values(format).some((v) => v != null) ? format : undefined };
    }
    // It did not know which list of the file a line belongs to either.
    if (next.list && first?.list?.id !== undefined && next.list.kind === first.list.kind && next.list.id === undefined)
      next.list = { ...next.list, id: first.list.id };
    if (!b.runs?.length) return next;
    return {
      ...next,
      runs: b.runs.map((r) => (r.origin === undefined ? r : { ...r, format: fill(r.format, words.get(r.origin), names) })),
    };
  });
}
