import { nextTick, ref, shallowRef, type ShallowRef } from 'vue';
import type { MdChange } from '@/bindings/MdChange';
import type { MdCommand } from '@/bindings/MdCommand';
import type { Desk } from '@/lib/markdown/desk';
import { guess, lines, toTable } from '@/lib/markdown/paste';
import { MOST_COLUMNS } from '@/lib/markdown/table';
import { put } from '@/lib/markdown/text';
import { problem } from '../notebook';
import { pastedPicture } from '../pictures';

/** What the tools need from the field that shows the note. */
export interface Field {
  focus: () => void;
  ends: (text: string) => string;
  make: (change: MdChange) => boolean;
}
interface Around {
  desk: Readonly<ShallowRef<Desk | undefined>>;
  /** Shows a message with a way to try again. */
  failed: (message: string, again?: () => void) => void;
  /** Saves what is open, then does something that takes a while. */
  run: (action: () => Promise<void>, focus?: boolean) => Promise<void>;
}

/** Everything that puts something into the open note: tools, menus, pasting and pictures. */
export function useWriting({ desk, failed, run }: Around) {
  const preview = ref(false),
    drawing = ref(false);
  const field = shallowRef<Field | null>(null);
  const pasteError = ref(''),
    pasteText = ref('');
  const focus = () => field.value?.focus();

  function format(command: MdCommand) {
    if (!desk.value || preview.value) return;
    void desk.value
      .command(command)
      .catch(() => failed('This cannot be done here. Choose whole lines without a line break inside and try again.'))
      .then(focus);
  }
  function insert(text: string) {
    const editor = desk.value;
    if (!editor || preview.value) return;
    const { start, end } = editor.selection.value;
    editor.edit(put(start, end, text));
    focus();
  }
  async function checklist() {
    try {
      await desk.value?.command({ do: 'tasks' });
      focus();
    } catch (e) {
      failed(problem(e), checklist);
    }
  }
  const insertTable = () => insert('\n\n| Column 1 | Column 2 |\n| --- | --- |\n|  |  |\n');
  function addItem() {
    const editor = desk.value;
    if (!editor) return;
    preview.value = false;
    const end = editor.lines.length;
    editor.edit(put(end, end, (end && !editor.lines.all().endsWith('\n') ? '\n' : '') + '- [ ] '));
    void nextTick(focus);
  }
  async function switchMode() {
    preview.value = !preview.value;
    if (!preview.value) {
      await nextTick();
      focus();
    }
  }

  // ---- pasting ----
  function putPaste(text: string) {
    const editor = desk.value;
    pasteText.value = '';
    if (!editor || !field.value) return;
    field.value.make(put(editor.selection.value.start, editor.selection.value.end, field.value.ends(text)));
    void nextTick(focus);
  }
  function putTable(rows: string[][], plain: boolean) {
    const table = toTable(rows, '', plain);
    if (rows.some((row) => row.length > MOST_COLUMNS || row.length > table.sides.length)) {
      pasteError.value = 'The table is too wide. Pasted the original text to keep every column.';
      putPaste(pasteText.value);
    } else putPaste('\n\n' + lines(table, '\n') + '\n');
  }
  function paste(e: ClipboardEvent) {
    const file = e.clipboardData?.files[0];
    if (!desk.value) return;
    pasteError.value = '';
    if (!file) {
      const text = e.clipboardData?.getData('text/plain');
      if (text && text.length <= 200000 && guess(text)) pasteText.value = text;
      else if (text) putPaste(text);
      return;
    }
    attach(file);
  }
  function attach(file: File) {
    const editor = desk.value;
    if (!editor || preview.value) return;
    if (file.size > 8 * 1024 * 1024 || !['image/png', 'image/jpeg', 'image/webp'].includes(file.type)) {
      pasteError.value = 'Paste a PNG, JPEG or WebP picture up to 8 MB.';
      return;
    }
    const { start, end } = editor.selection.value;
    void run(async () => {
      const markup = await pastedPicture(file);
      if (editor === desk.value) editor.edit(put(start, end, markup));
    }, true);
  }
  return {
    preview,
    drawing,
    field,
    focus,
    pasteError,
    pasteText,
    format,
    insert,
    checklist,
    insertTable,
    addItem,
    switchMode,
    putPaste,
    putTable,
    paste,
    attach,
  };
}
export type Writing = ReturnType<typeof useWriting>;
