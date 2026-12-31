import { onBeforeUnmount, ref, shallowRef } from 'vue';
import type { NoteFile } from '@/bindings/NoteFile';
import type { NotebookAsk } from '@/bindings/NotebookAsk';
import type { MarkdownOpened } from '@/bindings/MarkdownOpened';
import { call, asError } from '@/lib/bridge';
import { explain } from '@/lib/format';
import { ask, Desk } from '@/lib/markdown/desk';
import { unsaved } from '@/lib/store';
import { firstLine } from './organize';

/** What a list knows about a note without opening it. */
export interface Fact {
  /** The first picture that is kept in the notebook. */
  picture?: string;
  open?: number;
  done?: number;
  /** The words around what was searched for. */
  hit?: string;
}
export interface NoteList {
  facts?: Record<string, Fact>;
  /** Bare Markdown names from the last full listing, keyed by note id. */
  fileNames?: Record<string, string>;
  /** Second files of a note, by their ids, each with the id of the first one. */
  doubles?: Record<string, string>;
  /** Files that cannot be shown. */
  unread?: number;
  /** A restore that was stopped, and how far it could be ended. */
  restore?: {
    state: 'waiting' | 'unreadable' | 'ended' | 'remindersWaiting' | 'finished' | 'undoStopped';
    count: number;
    /** Earlier words of a note are only in the folder that was kept in the settings. */
    words?: boolean;
  };
  folderName?: string;
  notes: NoteFile[];
  deleted: NoteFile[];
}

const some = (n: number, noun: string) => n + ' ' + noun + (n === 1 ? '' : 's');
/** What a person has to know about a restore that was stopped. */
export function stoppedRestore({ state, count, words }: NonNullable<NoteList['restore']>): string {
  switch (state) {
    case 'waiting':
      return (
        'A restore was stopped, and ' +
        (count ? some(count, 'file') : 'the notebook') +
        ' could not be put back yet. Check that the notebook folder can be changed, then try again.'
      );
    case 'unreadable':
      return 'A restore was stopped, and what it did can’t be read. Keep a copy of your notes before you go on.';
    case 'ended':
      return (
        'A restore was stopped before it was complete. The notebook is as it was before.' +
        (count ? ' ' + some(count, 'file') + ' changed in the meantime and stayed. Look through your notes.' : '') +
        (words
          ? ' The earlier words of a note are in a folder whose name starts with kept-note-restore, in QuireHut’s settings folder.'
          : '')
      );
    case 'undoStopped':
      return 'An undo of a restore was stopped before it was complete. Some restored notes, files or reminders can still be here. Look for what is missing in Deleted and in the version history of a note.';
    case 'remindersWaiting':
      return 'A restore was stopped. Its notes are here, but QuireHut could not finish adding its reminders.';
    case 'finished':
      return (
        'A restore was stopped before its reminders were added. They were added now.' +
        (count ? ' ' + some(count, 'reminder') + ' changed in the meantime and stayed.' : '')
      );
  }
}

export const notebook = <T>(ask: NotebookAsk) => call('notebook', { ask }) as Promise<T>;
/** Ids that notes of other programs had before their first save, when only their place on the disk named them. */
const renewed = new Map<string, string>();
const followers = new Set<(from: string, to: string) => void>();
/** Whoever remembers a note by its id hears here that it got another one. */
export function followIds(f: (from: string, to: string) => void) {
  followers.add(f);
  return () => followers.delete(f);
}
export const idNow = (id: string): string => renewed.get(id) ?? id;
const firsts = new Map<string, string>();
/** The id that a note had when it was first seen here. A list keeps its row by this one, and with it the keyboard. */
export const idFirst = (id: string): string => firsts.get(id) ?? id;
/** Saves a note. All saving goes through here, so that everybody hears of a new id. */
export async function saveNote(note: NoteFile, session?: string): Promise<NoteFile> {
  const saved = await notebook<NoteFile>({ act: 'save', note, session });
  if (note.id && saved.id !== note.id && note.revision.startsWith('import-')) {
    renewed.set(note.id, saved.id);
    firsts.set(saved.id, idFirst(note.id));
    for (const f of followers) f(note.id, saved.id);
  }
  return saved;
}
/** Counts changes that were made to notes outside of the studio, so that an open note can look again. */
export const touched = ref(0);
export const problem = (e: unknown) => explain(asError(e)).title;
export const nameOf = (note: Pick<NoteFile, 'title'>) => note.title.trim() || 'Untitled';

export function useDraft(tab: string, saved: (note: NoteFile, before?: NoteFile) => void) {
  const note = shallowRef<NoteFile>();
  const desk = shallowRef<Desk>();
  const tags = ref('');
  const dirty = ref(false);
  const saving = ref(false);
  const failure = ref('');
  const copied = ref(false);
  /** What the file says after another program changed it while words here were not saved. */
  const theirs = shallowRef<NoteFile>();
  /** The note as it was last read or written, to tell a real change of the file from a touched one. */
  let base: NoteFile | undefined;
  /** The open note was made in this sitting. Its first line is its title until a person writes another one. */
  const made = ref(false);
  let unnamed = false;
  const same = (a: NoteFile, b: NoteFile) =>
    a.text === b.text &&
    a.title === b.title &&
    a.pinned === b.pinned &&
    a.tags.join('\n') === b.tags.join('\n') &&
    a.links.join('\n') === b.links.join('\n');
  const hasChanges = () => dirty.value || saving.value;
  unsaved.set(tab, hasChanges);
  const unfollow = followIds((from, to) => {
    if (note.value?.id === from) note.value = { ...note.value, id: to };
  });
  let pending: Promise<boolean> | undefined;
  let timer: ReturnType<typeof setTimeout>;
  function change(fields?: Partial<NoteFile>) {
    if (!note.value) return;
    if (fields) note.value = { ...note.value, ...fields };
    if (fields?.title !== undefined) unnamed = made.value && !fields.title.trim();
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
    theirs.value = base = undefined;
    note.value = undefined;
    desk.value = undefined;
    failure.value = '';
    dirty.value = made.value = unnamed = false;
  }
  let stopped = false;
  /** Opens a note. With `still`, only when that is true once everything is ready. Until then the old one can be written in. */
  async function edit(file?: NoteFile, still?: () => boolean) {
    const next = file ?? { id: '', title: '', text: '', tags: [], pinned: false, links: [], modified: 0, revision: '' };
    const opened = await ask<MarkdownOpened>({ act: 'new', name: 'Note.md', text: next.text });
    const editor = new Desk(opened);
    if (stopped || still?.() === false) {
      void editor.close();
      return false;
    }
    close();
    desk.value = editor;
    note.value = base = next;
    tags.value = next.tags.join(', ');
    made.value = unnamed = !file;
    editor.heard.add(() => change());
    return true;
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
        const text = desk.value.lines.all();
        if (unnamed) note.value = { ...note.value, title: firstLine(text) };
        const snapshot: NoteFile = { ...note.value, text };
        if (copy) Object.assign(snapshot, { id: '', revision: '', modified: 0 });
        dirty.value = false;
        let result: NoteFile;
        try {
          result = await saveNote(snapshot, desk.value.session);
        } catch (e) {
          if (stopped || copy || !snapshot.id || asError(e).code !== 'inputChanged' || !(await met(snapshot))) throw e;
          if (theirs.value) {
            dirty.value = true;
            return false;
          }
          continue;
        }
        if (stopped) return true;
        const before = base?.id && idNow(base.id) === result.id ? base : undefined;
        base = result;
        theirs.value = undefined;
        copy = false;
        const { id, revision, modified } = result;
        if (note.value.id && note.value.id !== id) copied.value = true;
        note.value = dirty.value ? { ...note.value, id, revision, modified } : result;
        saved(result, before);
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
  /** Looks at the file that could not be replaced. Says whether it is known now what to do. */
  async function met(mine: NoteFile) {
    const file = await notebook<NoteFile>({ act: 'read', id: mine.id }).catch(() => undefined);
    if (!file || !note.value || note.value.id !== mine.id || file.revision === mine.revision) return false;
    if ((base && same(file, base)) || same(file, mine)) {
      // Only its time or place on the disk changed. The words here go on from there.
      note.value = { ...note.value, id: file.id, revision: file.revision };
      dirty.value = true;
    } else if (base && same({ ...file, links: base.links }, base) && mine.links.join('\n') === base.links.join('\n')) {
      // QuireHut itself changed where a link leads, because the other note has a new id.
      base = { ...base, links: file.links };
      note.value = { ...note.value, id: file.id, links: file.links, revision: file.revision };
      dirty.value = true;
    } else if (theirs.value?.revision !== file.revision) theirs.value = file;
    return true;
  }
  /** Goes on with one of two versions. The other one is in the history afterwards, or in a note of its own. */
  async function settle(which: 'mine' | 'theirs' | 'both') {
    const file = theirs.value;
    if (!file || !note.value) return false;
    if (which === 'both') {
      theirs.value = undefined;
      dirty.value = true;
      return save(true);
    }
    note.value = { ...note.value, id: file.id, revision: file.revision };
    dirty.value = true;
    if (!(await save())) return false;
    theirs.value = undefined;
    if (which === 'mine' || !note.value) return true;
    const back = await saveNote({ ...file, id: note.value.id, revision: note.value.revision });
    saved(back, note.value);
    await edit(back);
    return true;
  }
  /** Shows what another program wrote into the open note, as long as nothing here waits to be saved. */
  async function look() {
    const own = note.value;
    if (!own?.id || hasChanges() || theirs.value) return;
    const file = await notebook<NoteFile>({ act: 'read', id: own.id }).catch(() => undefined);
    if (!file || note.value !== own || hasChanges() || file.revision === own.revision) return;
    if (same(file, own)) note.value = base = { ...own, id: file.id, revision: file.revision, modified: file.modified };
    else if (!(await edit(file, () => note.value === own && !hasChanges())) && note.value?.id === own.id && hasChanges())
      // Words were written while the other version was being opened. Both are shown, as at any other time.
      theirs.value ??= file;
  }
  function save(copy = false): Promise<boolean> {
    pending ??= write(copy).finally(() => {
      pending = undefined;
    });
    return pending;
  }
  onBeforeUnmount(() => {
    stopped = true;
    unfollow();
    close();
    if (unsaved.get(tab) === hasChanges) unsaved.delete(tab);
  });
  return { made, theirs, settle, look, note, desk, edit, close, change, save, saving, dirty, failure, copied, tags, setTags };
}
