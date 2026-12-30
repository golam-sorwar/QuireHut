import { nextTick, ref, shallowRef, type Ref, type ShallowRef } from 'vue';
import type { MdChange } from '@/bindings/MdChange';
import type { MdCommand } from '@/bindings/MdCommand';
import type { Desk } from '@/lib/markdown/desk';
import { item } from '@/lib/markdown/lists';
import { guess, lines, toTable } from '@/lib/markdown/paste';
import { MOST_COLUMNS } from '@/lib/markdown/table';
import { put } from '@/lib/markdown/text';
import { remembered } from '@/components/work/panels';
import type { Look } from '@/lib/markdown/inline';
import { problem } from '../notebook';
import { keep, pictureNotice, several, type NamedPicture } from '../pictures';
import { block, kindOf, type Kind, type Result } from './edits';
import { noteText, shapeOf, type Text } from './shapes';
import { tickTasks } from './ticks';

/** What the tools need from the field that shows the note. */
export interface Field {
  focus: () => void;
  ends: (text: string) => string;
  make: (change: MdChange) => boolean;
  /** Only the finished look has these. There, words and formats never leave loose signs behind. */
  put?: (words: string) => boolean;
  apply?: (r: Result) => boolean;
  look?: (look: Look, to?: string) => boolean;
  looks?: ReadonlySet<Look>;
  text?: () => Text;
}
const looks: Partial<Record<MdCommand['do'], Look>> = { strong: 'strong', emphasis: 'em', strike: 'strike', code: 'code' };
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
  /** The source is shown instead of the finished look. A person chooses that once for all notes. */
  const source: Ref<boolean> = remembered('notes.source', false);
  const field = shallowRef<Field | null>(null);
  const pasteError = ref(''),
    pasteText = ref('');
  const focus = () => field.value?.focus();

  function format(command: MdCommand) {
    if (!desk.value || preview.value) return;
    const own = looks[command.do];
    if (own && field.value?.look) {
      field.value.look(own);
      return focus();
    }
    const kind: Kind | undefined =
      command.do === 'heading'
        ? (command.level as Kind)
        : command.do === 'bullets' || command.do === 'numbers' || command.do === 'tasks'
          ? command.do
          : undefined;
    if (kind !== undefined && field.value?.apply && field.value.text) {
      const r = kindOf(field.value.text(), desk.value.selection.value, kind);
      if (r) field.value.apply(r);
      return focus();
    }
    void desk.value
      .command(command)
      .catch(() => failed('This cannot be done here. Choose whole lines without a line break inside and try again.'))
      .then(focus);
  }
  /** Underlines or highlights the chosen words. Markdown Studio has no command for these. */
  function look(what: 'under' | 'mark') {
    const editor = desk.value;
    if (!editor || preview.value) return;
    if (field.value?.look) {
      field.value.look(what);
      return focus();
    }
    const { start, end } = editor.selection.value,
      words = editor.lines.slice(start, end);
    if (!words.trim() || /[\r\n]/.test(words)) return failed('Choose words within one line first.');
    editor.edit(put(start, end, what === 'under' ? `<u>${words}</u>` : `==${words}==`));
    focus();
  }
  function insert(text: string) {
    const editor = desk.value;
    if (!editor || preview.value) return;
    const { start, end } = editor.selection.value;
    editor.edit(put(start, end, text));
    focus();
  }
  async function checklist() {
    if (field.value?.apply) return format({ do: 'tasks' });
    try {
      await desk.value?.command({ do: 'tasks' });
      focus();
    } catch (e) {
      failed(problem(e), checklist);
    }
  }
  /** What a tick from the keyboard did, for a screen reader. The cursor stays where it was. */
  const ticked = ref('');
  /** Ticks the tasks of the selected lines, or opens them again. Says whether there were any. */
  function tick(): boolean {
    const d = desk.value;
    if (!d || d.locked || preview.value) return false;
    const t = field.value?.text?.() ?? noteText(d.lines, d.state.value.lineEnd),
      { start, end } = d.selection.value;
    const line = d.lines.line(start),
      change = tickTasks(d.lines, start, end, (line) => shapeOf(t, line).kind === 'item');
    if (!change || !d.edit(change)) return false;
    const task = item(d.lines.text[line]!);
    ticked.value = task?.task
      ? (/\[ \]/.test(task.task) ? 'Open again: ' : 'Done: ') + (task.words.trim() || 'Checklist item')
      : '';
    return true;
  }
  /** Puts lines of their own into the note. Part of them can be selected. */
  function insertBlock(words: string, from?: number, to?: number): boolean {
    const f = field.value,
      d = desk.value;
    if (!f || !d || preview.value) return false;
    const text = f.text?.() ?? noteText(d.lines, d.state.value.lineEnd),
      made = block(text, d.selection.value.end, words, from, to);
    if (f.apply) f.apply(made);
    else if (!d.edit(made.change)) return false;
    focus();
    return true;
  }
  function insertTable() {
    // The first words are selected, so that writing goes on in their place.
    insertBlock('| Column 1 | Column 2 |\n| --- | --- |\n|  |  |', 2, 10);
  }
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
    if (field.value.put) field.value.put(text);
    else field.value.make(put(editor.selection.value.start, editor.selection.value.end, field.value.ends(text)));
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
    const files = [...(e.clipboardData?.files ?? [])];
    if (!desk.value) return;
    pasteError.value = '';
    if (!files.length) {
      const text = e.clipboardData?.getData('text/plain');
      if (text && text.length <= 200000 && guess(text)) pasteText.value = text;
      else if (text) putPaste(text);
      return;
    }
    attach(files);
  }
  /** Keep the readable pictures in order and report both omissions and conversions. */
  function attach(files: File[]) {
    const editor = desk.value;
    if (!editor || preview.value) return;
    const { start, end } = editor.selection.value;
    void run(async () => {
      const kept: NamedPicture[] = [],
        refused: string[] = [];
      for (const file of files) {
        try {
          if (!file.type.startsWith('image/')) throw new Error();
          kept.push({ name: file.name || 'Picture', ...(await keep(file)) });
        } catch {
          refused.push(file.name || 'Picture');
        }
      }
      if (editor !== desk.value) return;
      if (kept.length) {
        const markup = kept.map((x) => '![Picture](' + x.reference + ')').join('\n\n');
        if (field.value?.put) editor.selection.value = { start, end };
        const added = field.value?.put ? field.value.put(markup) : editor.edit(put(start, end, markup));
        if (!added) {
          pasteError.value = 'Nothing was added. Choose a place in the note and try again.';
          return;
        }
      }
      pasteError.value = [
        refused.length ? 'Not added: ' + several(refused) + '. Try PNG or JPEG. Drop other files on the note.' : '',
        pictureNotice(kept),
      ]
        .filter(Boolean)
        .join(' ');
    }, true);
  }
  async function switchSource() {
    source.value = !source.value;
    preview.value = false;
    await nextTick();
    focus();
  }
  return {
    source,
    switchSource,
    insertBlock,
    preview,
    drawing,
    field,
    focus,
    pasteError,
    pasteText,
    format,
    look,
    insert,
    checklist,
    tick,
    ticked,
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
