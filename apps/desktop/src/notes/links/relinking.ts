import type { NoteFile } from '@/bindings/NoteFile';
import { onBeforeUnmount, shallowRef } from 'vue';
import { Lines, moved } from '@/lib/markdown/text';
import { hunks, type Hunk } from '@/lib/markdown/diff';
import { renamed } from '../code';
import { idNow, notebook, saveNote, type NoteList, type useDraft } from '../notebook';
import { repairs, sources, type Rename } from './references';

const KEY = 'notes.relink';
interface Waiting {
  id: string;
  oldName?: string;
  /** The title that links still have. */
  from: string;
}
const remember = (value?: Waiting) => {
  try {
    if (value) localStorage.setItem(KEY, JSON.stringify(value));
    else localStorage.removeItem(KEY);
  } catch {
    // Without it, links still follow as long as the program runs.
  }
};
function remembered(): Waiting | undefined {
  try {
    const value = JSON.parse(localStorage.getItem(KEY) ?? 'null');
    if (
      typeof value?.id === 'string' &&
      typeof value.from === 'string' &&
      (value.oldName === undefined || typeof value.oldName === 'string')
    )
      return value;
  } catch {
    // Nothing that was written here.
  }
}
interface Around {
  draft: Pick<ReturnType<typeof useDraft>, 'note' | 'desk' | 'save' | 'change'>;
  list: () => NoteList | null | undefined;
  told: (changed: string[], failed: number) => Promise<void>;
  failed: (e: unknown, again: () => void) => void;
}
/**
 * After a new title the notes that name this one get it too. The title that links have is kept until they really have the
 * new one, so neither a failed save nor closing QuireHut in the wrong moment leaves them behind.
 */
export function useRelinking({ draft: { note, desk, save, change }, list, told, failed }: Around) {
  let oldName: string | undefined;
  const review = shallowRef<{
    items: { id: string; title: string; changes: Hunk[] }[];
    partial: boolean;
    finish: (ids: string[]) => void;
  }>();
  let stopped = false;
  onBeforeUnmount(() => {
    stopped = true;
    review.value?.finish([]);
  });
  let id = '',
    linked = '',
    /** Links should have followed, but the note could not be saved. */
    late = false,
    work: Promise<void> = Promise.resolve();
  /** Another note was opened. */
  function opened() {
    const own = note.value;
    late = false;
    if (own?.id && own.id === idNow(id)) return;
    const before = remembered();
    id = own?.id ?? '';
    oldName = before?.id === id ? before.oldName : list()?.fileNames?.[id];
    linked = before && id && idNow(before.id) === id ? before.from : (own?.title ?? '');
  }
  function saved(n: NoteFile) {
    // A copy is another note. Links go on to name the first one.
    if (id && idNow(id) !== n.id) linked = n.title;
    id = n.id;
    if (linked.trim() && n.title.trim() !== linked.trim()) remember({ id, from: linked, oldName });
    else if (remembered()?.id === id) remember();
    if (late) void follow();
  }
  /** Lets links follow a title that is written to its end. Not with every letter, as each one would change files. */
  function follow(): Promise<void> {
    const to = note.value?.title.trim();
    if (to && to !== linked.trim())
      work = work.then(step).catch((e) => {
        late = true;
        failed(e, () => void follow());
      });
    return work;
  }
  async function step() {
    const own = note.value,
      from = linked.trim(),
      to = own?.title.trim();
    if (!own || !to || to === from) return;
    if (from && !list()?.fileNames && desk.value && !desk.value.locked) {
      const edits = renamed(desk.value.lines, from, to),
        { start, end } = desk.value.selection.value;
      if (edits.length) desk.value.edit({ edits, selection: { start: moved(start, edits), end: moved(end, edits) } });
    }
    late = true;
    if (!(await save()) || !note.value?.id || idNow(id) !== note.value.id) return;
    late = false;
    if (from) await relink(id, from, to, oldName);
    const names = list()?.fileNames;
    oldName = names && (names[id] ?? (await notebook<NoteList>({ act: 'list' })).fileNames?.[id]);
    linked = to;
    if (remembered()?.id === id) remember();
  }
  async function relink(id: string, from: string, to: string, oldName?: string) {
    if (list()?.fileNames) return propose({ id, from, to, oldName });
    // Older notebooks can only update wiki links.
    const { changed, failed } = await notebook<{ changed: string[]; failed: number }>({ act: 'relink', id, from, to });
    await told(changed, failed);
  }
  async function propose(rename: Rename) {
    const book = await notebook<NoteList>({ act: 'list' });
    const target = book.notes.find((n) => n.id === rename.id);
    if (!target || target.title.trim() !== rename.to) throw Error();
    const found = await sources(rename.from);
    let partial = found.partial || !!book.unread;
    let remaining = 500;
    const plans = found.notes.flatMap((n) => {
      if (!remaining) {
        partial = true;
        return [];
      }
      const result = repairs(n, book, rename);
      if (result.skipped) partial = true;
      if (result.edits.length > remaining) {
        partial = true;
        return [];
      }
      remaining -= result.edits.length;
      return result.edits.length ? [{ n, ...result }] : [];
    });
    if (stopped) return;
    const items = plans.map(({ n, edits }) => ({ id: n.id, title: n.title, changes: hunks(new Lines(n.text), edits) }));
    const chosen =
      items.length || partial
        ? await new Promise<string[]>((finish) => {
            review.value = { items, partial, finish };
          })
        : [];
    review.value = undefined;
    if (stopped) return;
    const changed: string[] = [];
    let failed = 0;
    if (chosen.length) {
      const now = await notebook<NoteList>({ act: 'list' });
      const current = now.notes.find((n) => n.id === rename.id);
      const same = current?.revision === target.revision && now.fileNames?.[rename.id] === book.fileNames?.[rename.id];
      for (const { n, edits, links } of plans) {
        if (!chosen.includes(n.id) || stopped) continue;
        try {
          if (!same || now.notes.find((item) => item.id === n.id)?.revision !== n.revision) throw Error();
          const checked = repairs(n, now, rename).edits;
          if (
            checked.length !== edits.length ||
            checked.some(
              ({ range, text }, i) =>
                range.start !== edits[i]!.range.start || range.end !== edits[i]!.range.end || text !== edits[i]!.text,
            )
          )
            throw Error();
          if (n.id === note.value?.id) {
            const d = desk.value;
            if (!d || note.value.revision !== n.revision || d.lines.all() !== n.text) throw Error();
            const { start, end } = d.selection.value;
            if (!d.edit({ edits, selection: { start: moved(start, edits), end: moved(end, edits) } })) throw Error();
            if (links.some((raw, i) => raw !== n.links[i])) change({ links });
            if (!(await save())) throw Error();
          } else {
            const lines = new Lines(n.text);
            lines.apply(edits);
            await saveNote({ ...n, links, text: lines.all() });
          }
          changed.push(n.id);
        } catch {
          failed++;
        }
      }
    }
    await told(changed, failed);
  }
  /** Goes on with a title that was new when QuireHut was closed. */
  async function resume(notes: readonly NoteFile[]) {
    const before = remembered();
    if (!before) return;
    const own = notes.find((n) => n.id === before.id);
    if (own && own.id === note.value?.id) return follow();
    remember();
    if (own?.title.trim() && own.title.trim() !== before.from.trim())
      await relink(own.id, before.from, own.title.trim(), before.oldName);
  }
  return { opened, saved, follow, resume, review };
}
