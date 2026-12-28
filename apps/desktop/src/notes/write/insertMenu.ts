import { computed, nextTick, ref, shallowRef, watch, type ShallowRef } from 'vue';
import type { NoteFile } from '@/bindings/NoteFile';
import type { WorkAction } from '@/components/work/action';
import type { Desk } from '@/lib/markdown/desk';
import { put } from '@/lib/markdown/text';
import { nameOf } from '../notebook';
import type FinishedText from './FinishedText.vue';
import { regionAt } from './shapes';

interface Around {
  field: Readonly<ShallowRef<InstanceType<typeof FinishedText> | null>>;
  desk: () => Desk | undefined;
  /** What "/" offers. */
  items: () => WorkAction[];
  /** Notes that "[[" can link to. */
  notes: () => readonly NoteFile[];
  /** Tells that a note was chosen, so that the link means exactly this one. */
  linked: (note: NoteFile) => void;
}
const MOST = 8;
/** "/" and a few letters insert something, and "[[" links to a note, without leaving the keyboard. */
export function useInsertMenu({ field, desk, items, notes, linked }: Around) {
  const open = shallowRef<{ kind: 'insert' | 'note'; from: number; to: number; place: DOMRect }>(),
    query = ref('');
  let refused = false,
    seen = -1;
  function look() {
    const d = desk(),
      f = field.value;
    if (!d || !f) return (open.value = undefined);
    const { start, end } = d.selection.value,
      typed = d.version.value !== seen;
    seen = d.version.value;
    const found = start === end && f.here !== false ? before(f, end) : null;
    if (!found) {
      refused = false;
      return (open.value = undefined);
    }
    if (refused || (!open.value && !typed)) return;
    query.value = found.words;
    void nextTick(() => {
      const place = f.caret();
      if (place && d.selection.value.end === end) open.value = { kind: found.kind, from: end - found.length, to: end, place };
    });
  }
  function before(f: InstanceType<typeof FinishedText>, at: number) {
    const t = f.text(),
      r = regionAt(t, at);
    if (r.plain) return null;
    const all = t.l.text[r.line]!.slice(r.from, at - t.l.start(r.line)),
      words = all.slice(-242);
    // Behind other words a "/" is a part of them, as in "80 km /h".
    const slash = /^\s*\/(\p{L}{0,20})$/u.exec(all);
    if (slash) return { kind: 'insert' as const, words: slash[1]!, length: slash[1]!.length + 1 };
    const link = /\[\[([^[\]\r\n]{0,240})$/.exec(words);
    return link ? { kind: 'note' as const, words: link[1]!, length: link[0].length } : null;
  }
  watch([() => desk()?.version.value, () => desk()?.selection.value, field], look, { flush: 'post' });
  const chosen = new Map<WorkAction, NoteFile>();
  const list = computed<WorkAction[]>(() => {
    chosen.clear();
    if (open.value?.kind !== 'note') return open.value ? items() : [];
    const q = query.value.trim().toLocaleLowerCase(),
      seen = new Set<string>(),
      found: WorkAction[] = [];
    for (const n of notes()) {
      const name = nameOf(n);
      // A link holds only the name, so two notes of one name would write the same words.
      if (seen.has(name)) continue;
      seen.add(name);
      if (/[[\]|\r\n]/.test(name) || !name.toLocaleLowerCase().includes(q)) continue;
      const item: WorkAction = { label: name, icon: 'note', run: () => {} };
      chosen.set(item, n);
      found.push(item);
      if (found.length === MOST) break;
    }
    return found;
  });
  function pick(item: WorkAction) {
    const o = open.value,
      f = field.value;
    open.value = undefined;
    if (!o || !f) return;
    const note = chosen.get(item);
    if (!note) {
      f.make(put(o.from, o.to, ''));
      return item.run();
    }
    const closed = /^\]{0,2}/.exec(f.text().l.slice(o.to, o.to + 2))![0].length;
    linked(note);
    f.make(put(o.from, o.to + closed, '[[' + nameOf(note) + ']]'));
  }
  function close(): boolean {
    if (!open.value) return false;
    refused = true;
    open.value = undefined;
    return true;
  }
  /** The names of notes are chosen already, so the list shows all of them. */
  const typed = computed(() => (open.value?.kind === 'note' ? '' : query.value));
  return { open, query: typed, list, pick, close };
}
