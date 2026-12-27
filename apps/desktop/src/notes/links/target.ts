import { onBeforeUnmount } from 'vue';
import type { NoteFile } from '@/bindings/NoteFile';
import type { NoteList } from '../notebook';

interface Target {
  save: () => Promise<boolean>;
  changed: (list: NoteList, saved: NoteFile) => void;
}
let active: Target | undefined;

// The notebook is a single tab. Flush any pending typing before reading or attaching to its current note.
export function useLinkTarget(save: Target['save'], changed: Target['changed']) {
  const owner = { save, changed };
  active = owner;
  onBeforeUnmount(() => {
    if (active === owner) active = undefined;
  });
}
export async function ready() {
  return !active || active.save();
}
export function attached(list: NoteList, note: NoteFile) {
  active?.changed(list, note);
}
