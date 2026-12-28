import type { NoteFile } from '@/bindings/NoteFile';
import { moved } from '@/lib/markdown/text';
import { renamed } from '../code';
import { idNow, notebook, type useDraft } from '../notebook';

const KEY = 'notes.relink';
interface Waiting {
  id: string;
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
    if (typeof value?.id === 'string' && typeof value.from === 'string') return value;
  } catch {
    // Nothing that was written here.
  }
}
interface Around {
  draft: Pick<ReturnType<typeof useDraft>, 'note' | 'desk' | 'save'>;
  told: (changed: string[], failed: number) => Promise<void>;
  failed: (e: unknown, again: () => void) => void;
}
/**
 * After a new title the notes that name this one get it too. The title that links have is kept until they really have the
 * new one, so neither a failed save nor closing QuireHut in the wrong moment leaves them behind.
 */
export function useRelinking({ draft: { note, desk, save }, told, failed }: Around) {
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
    linked = before && id && idNow(before.id) === id ? before.from : (own?.title ?? '');
  }
  function saved(n: NoteFile) {
    // A copy is another note. Links go on to name the first one.
    if (id && idNow(id) !== n.id) linked = n.title;
    id = n.id;
    if (linked.trim() && n.title.trim() !== linked.trim()) remember({ id, from: linked });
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
    if (from && desk.value && !desk.value.locked) {
      const edits = renamed(desk.value.lines, from, to),
        { start, end } = desk.value.selection.value;
      if (edits.length) desk.value.edit({ edits, selection: { start: moved(start, edits), end: moved(end, edits) } });
    }
    late = true;
    if (!(await save()) || !note.value?.id || idNow(id) !== note.value.id) return;
    late = false;
    if (from) await relink(id, from, to);
    linked = to;
    if (remembered()?.id === id) remember();
  }
  async function relink(id: string, from: string, to: string) {
    const { changed, failed } = await notebook<{ changed: string[]; failed: number }>({ act: 'relink', id, from, to });
    await told(changed, failed);
  }
  /** Goes on with a title that was new when QuireHut was closed. */
  async function resume(notes: readonly NoteFile[]) {
    const before = remembered();
    if (!before) return;
    const own = notes.find((n) => n.id === before.id);
    if (own && own.id === note.value?.id) return follow();
    remember();
    if (own?.title.trim() && own.title.trim() !== before.from.trim()) await relink(own.id, before.from, own.title.trim());
  }
  return { opened, saved, follow, resume };
}
