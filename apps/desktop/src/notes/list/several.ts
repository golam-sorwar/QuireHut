import { computed, ref, shallowRef, watch } from 'vue';
import type { NoteFile } from '@/bindings/NoteFile';
import { notebook, type NoteList } from '../notebook';
import type { Notes } from './notes';

type Fields = Pick<NoteFile, 'tags' | 'pinned'>;
const words = (n: number) => (n === 1 ? '1 note' : n + ' notes');

/**
 * Changes several notes together. Each one is read and saved like a single one, so a note that changes in another
 * program meanwhile stays as it is and is counted instead.
 */
export function useSeveral(of: Notes, run: (action: () => Promise<void>) => Promise<void>, after: () => Promise<void>) {
  const choosing = ref(false),
    chosen = shallowRef<ReadonlySet<string>>(new Set()),
    message = ref('');
  const undo = shallowRef<() => void>();
  let last = '';
  /** Only what the list shows can be meant. */
  const ids = computed(() => of.shown.value.filter((n) => chosen.value.has(n.id)).map((n) => n.id));
  const pinned = computed(() => of.shown.value.filter((n) => chosen.value.has(n.id)).every((n) => n.pinned));
  function start(id?: string) {
    choosing.value = true;
    message.value = '';
    chosen.value = new Set(id ? [id] : []);
    last = id ?? '';
  }
  function stop() {
    choosing.value = false;
    chosen.value = new Set();
  }
  function toggle(id: string, range = false) {
    const next = new Set(choosing.value ? chosen.value : []);
    choosing.value = true;
    const list = of.shown.value.map((n) => n.id),
      [a, b] = [list.indexOf(last), list.indexOf(id)];
    if (range && a >= 0) for (const one of list.slice(Math.min(a, b), Math.max(a, b) + 1)) next.add(one);
    else if (!next.delete(id)) next.add(id);
    last = id;
    chosen.value = next;
  }
  const all = () => (chosen.value = new Set(of.shown.value.map((n) => n.id)));
  watch([of.query, of.filter, of.tag, of.folder], stop);

  function work(list: readonly string[], done: string, one: (id: string) => Promise<unknown>, back?: () => void) {
    return run(async () => {
      let failed = 0;
      message.value = 'Working on ' + words(list.length) + '…';
      for (const id of list) await one(id).catch(() => failed++);
      stop();
      const good = list.length - failed;
      message.value =
        (good ? done + ' ' + words(good) + '.' : '') +
        (failed ? ' ' + words(failed) + ' could not be changed. Open them to see why.' : '');
      undo.value = good ? back : undefined;
      of.books.value = await notebook<NoteList>({ act: 'list' });
      of.find();
      await after();
    });
  }
  /** Changes tags or pins. The way back only touches the notes that still have what was given to them here. */
  function change(done: string, make: (n: NoteFile) => Partial<Fields>) {
    const before = new Map<string, { old: Fields; now: string }>();
    const key = (n: Fields) => JSON.stringify([n.tags, n.pinned]);
    return work(
      ids.value,
      done,
      async (id) => {
        const note = await notebook<NoteFile>({ act: 'read', id }),
          next = { ...note, ...make(note) };
        if (key(next) === key(note)) return;
        const saved = await notebook<NoteFile>({ act: 'save', note: next });
        before.set(saved.id, { old: { tags: note.tags, pinned: note.pinned }, now: key(saved) });
      },
      () =>
        void work([...before.keys()], 'Changed back', async (id) => {
          const note = await notebook<NoteFile>({ act: 'read', id }),
            { old, now } = before.get(id)!;
          if (key(note) !== now) throw new Error();
          await notebook<NoteFile>({ act: 'save', note: { ...note, ...old } });
        }),
    );
  }
  const move = (folder: string) =>
    change(folder ? 'Moved' : 'Took out of folders', (n) => ({
      tags: [...n.tags.filter((t) => !t.startsWith('folder/')), ...(folder ? ['folder/' + folder] : [])],
    }));
  const addTag = (tag: string) => change('Tagged', (n) => ({ tags: [...new Set([...n.tags, tag])] }));
  function pin() {
    const next = !pinned.value;
    return change(next ? 'Pinned' : 'Unpinned', () => ({ pinned: next }));
  }
  function remove() {
    const gone: string[] = [];
    return work(
      ids.value,
      'Moved to Deleted:',
      async (id) => {
        const { revision } = await notebook<NoteFile>({ act: 'read', id });
        await notebook({ act: 'delete', id, revision });
        gone.push(id);
      },
      () => void work([...gone], 'Brought back', (id) => notebook({ act: 'restore', id })),
    );
  }
  return { choosing, chosen, ids, pinned, message, undo, start, stop, toggle, all, move, addTag, pin, remove };
}
export type Several = ReturnType<typeof useSeveral>;
