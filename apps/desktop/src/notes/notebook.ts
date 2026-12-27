import { onBeforeUnmount, ref, shallowRef } from 'vue';
import type { NoteFile } from '@/bindings/NoteFile';
import type { NotebookAsk } from '@/bindings/NotebookAsk';
import type { MarkdownOpened } from '@/bindings/MarkdownOpened';
import { call, asError } from '@/lib/bridge';
import { explain } from '@/lib/format';
import { ask, Desk } from '@/lib/markdown/desk';
import { unsaved } from '@/lib/store';

export interface NoteList {
  folderName?: string;
  notes: NoteFile[];
  deleted: NoteFile[];
}

export const notebook = <T>(ask: NotebookAsk) => call('notebook', { ask }) as Promise<T>;
export const problem = (e: unknown) => explain(asError(e)).title;
export const nameOf = (note: NoteFile) => note.title.trim() || 'Untitled';

export function useDraft(tab: string, saved: (note: NoteFile) => void) {
  const note = shallowRef<NoteFile>();
  const desk = shallowRef<Desk>();
  const tags = ref('');
  const dirty = ref(false);
  const saving = ref(false);
  const failure = ref('');
  const copied = ref(false);
  const hasChanges = () => dirty.value || saving.value;
  unsaved.set(tab, hasChanges);
  let pending: Promise<boolean> | undefined;
  let timer: ReturnType<typeof setTimeout>;
  function change(fields?: Partial<NoteFile>) {
    if (!note.value) return;
    if (fields) note.value = { ...note.value, ...fields };
    dirty.value = true;
    clearTimeout(timer);
    // Only the body has Markdown draft recovery while the user is typing.
    // Send titles, tags, pins and links through the same serial writer right away.
    if (fields) void save();
    else timer = setTimeout(() => void save(), 400);
  }
  function setTags(value: string) {
    tags.value = value;
    change({
      tags: [
        ...new Set(
          value
            .split(',')
            .map((s) => s.trim())
            .filter(Boolean),
        ),
      ],
    });
  }
  function close() {
    clearTimeout(timer);
    const old = desk.value;
    if (old) {
      old.heard.clear();
      // Let the last editor step finish before closing its temporary session.
      void old.flush().finally(() => old.close());
    }
    copied.value = false;
    note.value = undefined;
    desk.value = undefined;
    failure.value = '';
    dirty.value = false;
  }
  let stopped = false;
  async function edit(file?: NoteFile) {
    const next = file ?? { id: '', title: '', text: '', tags: [], pinned: false, links: [], modified: 0, revision: '' };
    const opened = await ask<MarkdownOpened>({ act: 'new', name: 'Note.md', text: next.text });
    const editor = new Desk(opened);
    if (stopped) return editor.close();
    close();
    desk.value = editor;
    note.value = next;
    tags.value = next.tags.join(', ');
    editor.heard.add(() => change());
  }

  // At most one write uses the current revision. Edits made while it is running
  // use the new id and revision, including the first write of an untitled note.
  async function write(copy: boolean) {
    saving.value = true;
    failure.value = '';
    try {
      while (dirty.value && note.value && desk.value) {
        clearTimeout(timer);
        await desk.value.flush();
        if (!desk.value || !note.value || stopped) return false;
        const snapshot: NoteFile = { ...note.value, text: desk.value.lines.all() };
        if (copy) Object.assign(snapshot, { id: '', revision: '', modified: 0 });
        dirty.value = false;
        const result = await notebook<NoteFile>({ act: 'save', note: snapshot, session: desk.value.session });
        if (stopped) return true;
        copy = false;
        const { id, revision, modified } = result;
        if (note.value.id && note.value.id !== id) copied.value = true;
        note.value = dirty.value ? { ...note.value, id, revision, modified } : result;
        saved(result);
      }
      return true;
    } catch (e) {
      dirty.value = true;
      failure.value = problem(e);
      clearTimeout(timer);
      return false;
    } finally {
      saving.value = false;
    }
  }
  function save(copy = false): Promise<boolean> {
    pending ??= write(copy).finally(() => {
      pending = undefined;
    });
    return pending;
  }
  onBeforeUnmount(() => {
    stopped = true;
    close();
    if (unsaved.get(tab) === hasChanges) unsaved.delete(tab);
  });
  return { note, desk, edit, close, change, save, saving, dirty, failure, copied, tags, setTags };
}
