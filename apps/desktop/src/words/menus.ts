import { computed, shallowRef, type Ref } from 'vue';
import type { MenuEntry } from '@/components/work/action';
import { label as keyLabel } from '@/lib/shortcuts';
import type { WordEditor } from './editor';
import { alignItems, gapItems, highlightItems, spacingItems, styleItems, textItems, type Formatting } from './formatting';
import type { Appearance } from './layout';
import { valid } from './runs';

interface Actions {
  file: boolean;
  /** A header or footer is open. Only the looks of letters can change there. */
  inEdge: Ref<boolean>;
  pending: Ref<number>;
  rail: Ref<boolean>;
  pages: Ref<boolean>;
  panel: Ref<boolean>;
  canInsert: Ref<boolean>;
  canSetPaper: Ref<boolean>;
  canWriteLetters: Ref<boolean>;
  save: (format?: string) => Promise<boolean>;
  close: () => void;
  find: () => void;
  details: () => void;
  check: () => void;
  field: () => void;
  bibliography: () => void;
  caption: (reference: boolean) => void;
  symbol: () => void;
  styles: () => void;
  /** Templates and texts that are kept for other documents. */
  shelf: (kind: 'template' | 'text') => void;
  /** Reads the last saved copy back. */
  inspect: () => void;
  canInspect: Ref<boolean>;
  paragraph: () => void;
  showPages: (on: boolean) => void;
  toggleReview: () => void;
  quiet: Ref<boolean>;
  /** The text stands on pages, and not on one long sheet. */
  paged: Ref<boolean>;
  ruler: Ref<boolean>;
  setPaper: () => void;
  edge: (part: 'headers' | 'footers') => void;
  numbers: () => void;
  divide: () => void;
  picture: () => void;
  table: () => void;
  note: (kind: 'Link' | 'Footnote' | 'Endnote') => void;
  contents: () => void;
  letters: () => void;
  older: (restore: boolean) => void;
  sendTo: () => void;
  remind: () => void;
  resolveAll: (accept: boolean) => void;
}
/** Every command of the Word editor, once, under the menu where Word users look for it. */
export function wordMenus(editor: WordEditor, a: Actions) {
  const { ready, busy, back, forward, canFormat, activeFormat, selected, mode } = editor;
  const { undo, mark, format, listStyle, append, indent, clear } = editor;
  const { pending, rail, pages, panel, canInsert, canSetPaper, canWriteLetters } = a;
  const copied = shallowRef<Appearance>();
  const formatting = computed<Formatting | undefined>(() =>
    activeFormat.value
      ? { block: activeFormat.value, disabled: !canFormat.value && !a.inEdge.value, apply: mark, change: format }
      : undefined,
  );
  return computed<Record<string, MenuEntry[]>>(() => {
    const list = (kind: Parameters<typeof listStyle>[0], label: string, icon: MenuEntry['icon']): MenuEntry => ({
      label,
      icon,
      disabled: !canFormat.value,
      ...(kind === 'bullet' || kind === 'number' ? { checked: selected.value?.list?.kind === kind } : {}),
      run: () => listStyle(kind),
    });
    const f = formatting.value;
    const p = f && { ...f, disabled: f.disabled || a.inEdge.value };
    return {
      File: [
        { label: 'Save a Word copy', icon: 'save', keys: keyLabel('Mod+S'), run: () => void a.save(), disabled: !ready.value },
        {
          label: 'Export',
          icon: 'extract',
          disabled: !ready.value,
          items: [
            { label: 'Export full PDF', icon: 'doc', run: () => void a.save('pdf'), disabled: !ready.value },
            { label: 'Choose PDF pages', icon: 'book', run: () => a.showPages(true), disabled: !ready.value },
            ...(['html', 'md', 'txt'] as const).map((format) => ({
              label: 'Export ' + (format === 'md' ? 'Markdown' : format.toUpperCase()),
              icon: 'doc' as const,
              run: () => void a.save(format),
              disabled: !ready.value,
            })),
          ],
        },
        { label: 'Save as template', icon: 'copy', run: () => a.shelf('template'), disabled: !ready.value },
        { label: 'Check before sharing', icon: 'check', run: a.check, disabled: !ready.value },
        { label: 'Check the saved copy', icon: 'search', run: a.inspect, disabled: !ready.value || !a.canInspect.value },
        { label: 'Send to…', icon: 'arrow', run: a.sendTo, disabled: !ready.value },
        { label: 'Document details', icon: 'doc', run: a.details, disabled: !ready.value },
        ...(canSetPaper.value
          ? [
              {
                label: 'Page setup',
                icon: 'page' as const,
                divide: true,
                run: () => a.setPaper(),
                disabled: !ready.value,
              },
            ]
          : []),
        ...(a.file
          ? []
          : [{ label: 'Return to documents', icon: 'left' as const, divide: true, run: a.close, disabled: busy.value }]),
      ],
      Edit: [
        { label: 'Undo', icon: 'undo', keys: keyLabel('Mod+Z'), run: () => undo(), disabled: busy.value || !back.value.length },
        {
          label: 'Redo',
          icon: 'redo',
          keys: keyLabel('Mod+Shift+Z'),
          run: () => undo(true),
          disabled: busy.value || !forward.value.length,
        },
        { label: 'Find and replace', icon: 'search', keys: keyLabel('Mod+F'), divide: true, run: a.find },
      ],
      View: [
        { label: 'Outline', icon: 'sidebar', checked: rail.value, run: () => (rail.value = !rail.value) },
        {
          label: 'Draft without pages',
          icon: 'edit-text',
          checked: !a.paged.value,
          run: () => (a.paged.value = !a.paged.value),
          disabled: !ready.value,
        },
        {
          label: 'Ruler',
          icon: 'ruler',
          checked: a.ruler.value && a.paged.value,
          run: () => (a.ruler.value = !a.ruler.value),
          disabled: !ready.value || !a.paged.value,
        },
        {
          label: 'PDF preview',
          icon: 'book',
          checked: pages.value,
          run: () => a.showPages(!pages.value),
          disabled: !ready.value,
        },
        { label: 'Review', icon: 'note', checked: panel.value && !pages.value, run: a.toggleReview },
        { label: 'Focus on writing', icon: 'edit-text', checked: a.quiet.value, run: () => (a.quiet.value = !a.quiet.value) },
        ...(a.file ? [{ label: 'Original pages', icon: 'doc' as const, divide: true, run: a.close, disabled: busy.value }] : []),
      ],
      Insert: [
        { label: 'Insert picture', icon: 'image', run: a.picture, disabled: !canInsert.value },
        { label: 'Insert table', icon: 'table', run: a.table, disabled: !canInsert.value },
        { label: 'Insert caption', icon: 'numbers', run: () => a.caption(false), disabled: !canInsert.value },
        { label: 'Cross-reference', icon: 'hash', run: () => a.caption(true), disabled: !canInsert.value },
        {
          label: 'Symbol',
          icon: 'text',
          run: a.symbol,
          disabled: !canFormat.value || editor.current().start !== editor.current().end,
        },
        { label: 'Reusable text', icon: 'paste', run: () => a.shelf('text'), disabled: !canInsert.value },
        { label: 'Repeated field', icon: 'text', run: a.field, disabled: !canInsert.value },
        {
          label: 'Link',
          icon: 'link',
          keys: keyLabel('Mod+K') + ' in text',
          run: () => a.note('Link'),
          disabled: !canFormat.value,
        },
        { label: 'Footnote', icon: 'note', run: () => a.note('Footnote'), disabled: !canFormat.value },
        { label: 'Endnote', icon: 'note', run: () => a.note('Endnote'), disabled: !canFormat.value },
        { label: 'Sources and references', icon: 'book', run: a.bibliography, disabled: !canInsert.value },
        { label: 'Contents list', icon: 'numbers', run: a.contents, disabled: !canInsert.value },
        {
          label: 'Page break before',
          icon: 'page-break',
          divide: true,
          checked: !!f?.block.format?.pageBreak,
          run: () => mark({ pageBreak: !selected.value?.format?.pageBreak }),
          disabled: !canFormat.value,
        },
        ...(canSetPaper.value
          ? [
              {
                label: 'Section break',
                icon: 'page-break' as const,
                disabled: !ready.value,
                run: a.divide,
              },
              {
                label: 'Header',
                icon: 'edge-top' as const,
                divide: true,
                disabled: !ready.value,
                run: () => a.edge('headers'),
              },
              { label: 'Footer', icon: 'edge-bottom' as const, disabled: !ready.value, run: () => a.edge('footers') },
              { label: 'Page numbers', icon: 'hash' as const, disabled: !ready.value, run: a.numbers },
            ]
          : []),
        { label: 'Add paragraph', icon: 'plus', divide: true, run: append, disabled: !ready.value },
      ],
      Format:
        f && p
          ? [
              { label: 'Text', icon: 'bold', items: textItems(f) },
              { label: 'Highlight', icon: 'highlight', items: highlightItems(f) },
              { label: 'Paragraph style', icon: 'text', items: styleItems(p) },
              { label: 'Change styles', icon: 'roller', run: a.styles, disabled: !ready.value || a.inEdge.value },
              {
                label: 'Paragraph settings',
                icon: 'line-space',
                disabled: !canFormat.value || !valid(editor.blocks.value, editor.current()),
                run: a.paragraph,
              },
              { label: 'Alignment', icon: 'align-left', items: alignItems(p) },
              { label: 'Line spacing', icon: 'line-space', items: [...spacingItems(p), ...gapItems(p)] },
              { label: 'Indent more', icon: 'indent-more', disabled: !canFormat.value, run: () => indent(1) },
              { label: 'Indent less', icon: 'indent-less', disabled: !canFormat.value, run: () => indent(-1) },
              { label: 'Clear formatting', icon: 'clear-format', disabled: !canFormat.value, run: clear },
              {
                label: 'Lists',
                icon: 'bullets',
                items: [
                  list('bullet', 'Bulleted list', 'bullets'),
                  list('number', 'Numbered list', 'numbers'),
                  { ...list('deeper', 'Increase list level', 'indent-more'), divide: true },
                  list('less', 'Decrease list level', 'indent-less'),
                ],
              },
              {
                label: 'Copy formatting',
                icon: 'roller',
                divide: true,
                run: () => (copied.value = { ...activeFormat.value?.format }),
                disabled: f.disabled,
              },
              {
                label: 'Paste formatting',
                icon: 'paste',
                run: () => mark({ ...copied.value }),
                disabled: !copied.value || f.disabled,
              },
            ]
          : [],
      Tools: [
        { label: 'Remind me', icon: 'bell', run: a.remind, disabled: !ready.value },
        { label: 'Letters from a list', icon: 'copy', run: () => a.letters(), disabled: !canWriteLetters.value },
        { label: 'Compare with earlier DOCX', icon: 'compare', run: () => a.older(false), disabled: !ready.value },
        { label: 'Restore paragraph from DOCX', icon: 'undo', run: () => a.older(true), disabled: !canInsert.value },
        {
          label: 'Suggest changes while writing',
          icon: 'pen',
          divide: true,
          checked: mode.value === 'suggest',
          run: () => (mode.value = mode.value === 'suggest' ? 'edit' : 'suggest'),
        },
        { label: 'Accept all', icon: 'check', run: () => a.resolveAll(true), disabled: !pending.value || busy.value },
        { label: 'Refuse all', icon: 'close', run: () => a.resolveAll(false), disabled: !pending.value || busy.value },
      ],
    };
  });
}
