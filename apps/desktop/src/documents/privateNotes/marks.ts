import { shallowRef, type ShallowRef } from 'vue';
import type { ReadingPlace } from '@/bindings/ReadingPlace';
import type { Editor } from '@/lib/editor';

interface Marks {
  places: ShallowRef<ReadingPlace[]>;
  open?: (page: number) => void;
}

// Page views are virtualised. Their marks share the mounted reader's state,
// never a file name or another editor's temporary notes.
const readers = new WeakMap<Editor, Marks>();
export function marksFor(editor: Editor): Marks {
  let marks = readers.get(editor);
  if (!marks) {
    marks = { places: shallowRef([]) };
    readers.set(editor, marks);
  }
  return marks;
}
