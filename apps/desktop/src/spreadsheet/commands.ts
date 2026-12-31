import { ref } from 'vue';
import type { IconName } from '@/lib/icons';
import type { MenuEntry, WorkAction } from '@/components/work/action';
import { label as keys, pressed } from '@/lib/shortcuts';
import { borderKinds, borderStyle, turns, type StyleOf } from './borders';
import type { Style } from './edit';

/** What each command is called, its picture and its shortcut. Both spreadsheet screens share these. */
const names = {
  new: ['New spreadsheet', 'plus-page'],
  open: ['Open another spreadsheet…', 'open'],
  save: ['Save a copy', 'save', 'Mod+S'],
  replace: ['Replace this file…', 'retry'],
  export: ['Export…', 'extract'],
  sendTo: ['Send to…', 'arrow'],
  addToNote: ['Add to note…', 'note'],
  remind: ['Remind me…', 'bell'],
  csv: ['Save visible rows as CSV', 'doc'],
  print: ['Print…', 'print', 'Mod+P'],
  undo: ['Undo', 'undo', 'Mod+Z'],
  redo: ['Redo', 'redo', 'Mod+Shift+Z'],
  edit: ['Edit cell', 'pen', 'F2'],
  copy: ['Copy', 'copy', 'Mod+C'],
  pasteFormulas: ['Paste formulas…', 'paste'],
  pasteSpecial: ['Paste special…', 'paste'],
  bulk: ['Bulk edit…', 'layers'],
  fill: ['Fill down', 'down', 'Mod+D'],
  series: ['Fill series', 'layers'],
  find: ['Find', 'search', 'Mod+F'],
  goTo: ['Go to…', 'arrow', 'Mod+G'],
  keyboard: ['Keyboard shortcuts', 'info'],
  clear: ['Clear selected cells', 'close', 'Delete'],
  deleteRow: ['Delete row', 'trash'],
  deleteColumn: ['Delete column', 'trash'],
  layout: ['More workbook changes…', 'sliders'],
  freezeRow: ['First row', 'freeze'],
  freezeColumn: ['First column', 'freeze'],
  freezeHere: ['Freeze panes here', 'freeze'],
  unfreeze: ['Unfreeze panes', 'close'],
  hideRow: ['Hide row', 'hide'],
  unhideRows: ['Unhide rows', 'table'],
  hideColumn: ['Hide column', 'hide'],
  unhideColumns: ['Unhide columns', 'table'],
  groupRows: ['Group rows', 'group'],
  ungroupRows: ['Ungroup rows', 'table'],
  groupColumns: ['Group columns', 'group'],
  ungroupColumns: ['Ungroup columns', 'table'],
  foldRows: ['Fold or show rows', 'minus'],
  foldColumns: ['Fold or show columns', 'minus'],
  reading: ['How was this read?', 'info'],
  rowAbove: ['Insert row above', 'row-above'],
  rowBelow: ['Insert row below', 'row-below'],
  columnLeft: ['Insert column left', 'column-left'],
  columnRight: ['Insert column right', 'column-right'],
  rowEnd: ['Add row at bottom', 'row-below'],
  columnEnd: ['Add column at right', 'column-right'],
  addSheet: ['New sheet…', 'plus-page'],
  ticks: ['Tick boxes', 'checklist'],
  choices: ['Dropdown list…', 'choices'],
  link: ['Link…', 'link', 'Mod+K'],
  comment: ['Comment…', 'note', 'Shift+F2'],
  merge: ['Merge selected cells', 'merge-cells'],
  unmerge: ['Unmerge cells', 'table'],
  highlight: ['Highlight cells…', 'highlight'],
  colourRule: ['Colour rules…', 'fill-colour'],
  split: ['Split text into columns…', 'column-right'],
  dedupe: ['Remove duplicates…', 'layers'],
  checks: ['Check typed values…', 'choices'],
  names: ['Names…', 'text'],
  table: ['Table…', 'table'],
  protect: ['Protect this sheet', 'lock'],
  unprotect: ['Turn off protection', 'unlock'],
  unlock: ['Leave these cells open', 'unlock'],
  lock: ['Lock these cells', 'lock'],
  copyLook: ['Copy formatting', 'roller'],
  pasteLook: ['Paste formatting', 'paste'],
  sortUp: ['Sort ascending', 'sort-up'],
  sortDown: ['Sort descending', 'sort-down'],
  clearSort: ['Clear sort', 'history'],
  filter: ['Filter', 'filter'],
  saveView: ['Save this view…', 'layers'],
  calculate: ['Calculate now', 'sigma', 'F9'],
  fileSettings: ['Settings of this file…', 'sliders'],
  slicer: ['Slicer for this column', 'choices'],
  original: ['Original order', 'history'],
  back: ['Back to summary', 'left'],
  clean: ['Clean', 'broom'],
  compare: ['Compare two files', 'compare'],
  refreshData: ['Refresh data…', 'history'],
  earlier: ['Put cells back from an earlier file…', 'history'],
  checkCopy: ['Check the saved copy…', 'checklist'],
  audit: ['Check workbook', 'checklist'],
  trace: ['Trace formula', 'sigma'],
  summary: ['Summary', 'table'],
  chart: ['Chart', 'chart'],
  insertChart: ['Insert chart', 'chart'],
  insertPicture: ['Picture in this cell…', 'image'],
  bigNumber: ['Large number…', 'hash'],
} as const satisfies Record<string, readonly [string, IconName, string?]>;
export type CommandId = keyof typeof names;
export interface Handler {
  run: () => void;
  disabled?: boolean;
  /** On or off, for a panel that is open. */
  on?: boolean;
  /** Added to the name, such as why it is unavailable. */
  note?: string;
}
/** Commands a screen can do. One that is missing is not shown at all. */
export type Handlers = Partial<Record<CommandId, Handler>>;
export const nameOf = (id: CommandId): string => names[id][0];
export const iconOf = (id: CommandId): IconName => names[id][1];
export const shortcutOf = (id: CommandId) => {
  const key = (names[id] as readonly string[])[2];
  return key ? keys(key) : '';
};
export const hintOf = (id: CommandId): string => {
  const key = shortcutOf(id);
  return key ? `${names[id][0]} (${key})` : names[id][0];
};

/** The commands that can be used now, for the right-click menu of the cells. A line stands between the groups. */
export const gridMenu = (h: Handlers, groups: readonly (readonly CommandId[])[]): WorkAction[] =>
  groups.flatMap((ids) =>
    ids
      .flatMap((id): WorkAction[] => {
        const command = h[id];
        if (!command || command.disabled) return [];
        const key = shortcutOf(id);
        return [{ label: nameOf(id), icon: iconOf(id), run: command.run, ...(key ? { keys: key } : {}) }];
      })
      .map((entry, i) => ({ ...entry, divide: !i })),
  );

export type GridTool = 'goTo' | 'bulk' | 'keyboard';
/** CSV source lines can exceed Excel's last row. Only the sheet knows which ones are visible. */
export function gridCell(address: string, labels: string[]) {
  const parts = /^\$?([a-z]{1,3})\$?([1-9]\d{0,9})$/i.exec(address.trim());
  if (parts) return { column: labels.indexOf(parts[1]!.toUpperCase()) + 1, source: Number(parts[2]) };
}
export function useGridTools() {
  const tool = ref<GridTool>();
  const tools = (disabled: boolean, editable: boolean): Handlers => ({
    goTo: { run: () => (tool.value = 'goTo'), disabled },
    keyboard: { run: () => (tool.value = 'keyboard') },
    ...(editable ? { bulk: { run: () => (tool.value = 'bulk'), disabled } } : {}),
  });
  function goKey(e: KeyboardEvent, commands: Handlers) {
    if (e.defaultPrevented || e.isComposing || e.target !== e.currentTarget || pressed(e) !== names.goTo[2]) return false;
    e.preventDefault();
    e.stopPropagation();
    if (!commands.goTo?.disabled) commands.goTo?.run();
    return true;
  }
  return { tool, tools, goKey };
}

export interface Formatting {
  look: Style;
  /** The first selected cell as it is shown. */
  text: string;
  disabled: boolean;
  apply: (style: StyleOf) => void;
  /** Starts a formula with this function. */
  insert: (name: string) => void;
}

const symbols = ['$', '€', '£', '¥'] as const;
export type Symbol = (typeof symbols)[number];
const euro = /^(AT|BE|BG|CY|DE|EE|ES|FI|FR|GR|HR|IE|IT|LT|LU|LV|MT|NL|PT|SI|SK)$/;
/** The currency people most likely want, from the language and region of this computer. */
export function homeCurrency(language = navigator.language): Symbol {
  const region = /-([A-Z]{2})\b/.exec(language)?.[1] ?? '';
  return euro.test(region) ? '€' : region === 'GB' ? '£' : region === 'JP' || region === 'CN' ? '¥' : '$';
}
export const currency = (symbol: Symbol): Style => ({ format: 'currency', symbol, decimals: 2 });
export const percent: Style = { format: 'percent', decimals: 2 };

/** One decimal more or fewer, keeping the kind of number the cell already shows. */
export function decimals(look: Style, text: string, by: 1 | -1): Style {
  const known = look.format && look.format !== 'general' && look.format !== 'date' ? look.format : undefined;
  const sign = symbols.find((s) => text.includes(s));
  const format = known ?? (/%\s*$/.test(text) ? 'percent' : sign ? 'currency' : 'number');
  const now = known ? (look.decimals ?? 2) : (/[.,](\d+)\D*$/.exec(text)?.[1]?.length ?? 0);
  const symbol = format === 'currency' ? (look.symbol ?? sign) : undefined;
  return { format, decimals: Math.max(0, Math.min(10, now + by)), ...(symbol ? { symbol } : {}) };
}
export const cleared: Style = { reset: true, format: 'general' };
export const fonts = ['Arial', 'Calibri', 'Cambria', 'Courier New', 'Georgia', 'Times New Roman', 'Verdana'];
export const functions = [
  ['SUM', 'Sum'],
  ['AVERAGE', 'Average'],
  ['COUNT', 'Count'],
  ['MAX', 'Largest'],
  ['MIN', 'Smallest'],
] as const;
export const functionItems = (f: Formatting): MenuEntry[] =>
  functions.map(([name, words]) => ({
    label: `${words} · ${name}`,
    icon: 'sigma',
    disabled: f.disabled,
    run: () => f.insert(name),
  }));
export function numberItems({ look, text, disabled, apply }: Formatting): MenuEntry[] {
  const is = (format: Style['format'], symbol?: string) =>
    look.format === format && (!symbol || (look.symbol ?? '$') === symbol) ? { checked: true } : {};
  return [
    { label: 'Automatic', icon: 'text', disabled, ...is('general'), run: () => apply({ format: 'general' }) },
    { label: 'Number · 1,234.00', icon: 'hash', disabled, ...is('number'), run: () => apply({ format: 'number', decimals: 2 }) },
    { label: 'Percent · 12.50%', icon: 'percent', disabled, ...is('percent'), run: () => apply(percent) },
    { label: 'Date · 2025-03-01', icon: 'history', disabled, ...is('date'), run: () => apply({ format: 'date' }) },
    ...symbols.map((s, i): MenuEntry => ({
      label: `${{ $: 'Dollar', '€': 'Euro', '£': 'Pound', '¥': 'Yen' }[s]} · ${s}1,234.00`,
      disabled,
      divide: !i,
      ...is('currency', s),
      run: () => apply(currency(s)),
    })),
    {
      label: 'Fewer decimals',
      icon: 'decimal-less',
      disabled,
      divide: true,
      run: () => apply(decimals(look, text, -1)),
    },
    { label: 'More decimals', icon: 'decimal-more', disabled, run: () => apply(decimals(look, text, 1)) },
  ];
}
export function alignItems({ look, disabled, apply }: Formatting): MenuEntry[] {
  return (
    [
      ['left', 'Left', 'align-left'],
      ['center', 'Centre', 'align-centre'],
      ['right', 'Right', 'align-right'],
    ] as const
  ).map(([align, label, icon]) => ({ label, icon, disabled, checked: look.align === align, run: () => apply({ align }) }));
}
export function placeItems({ look, disabled, apply }: Formatting): MenuEntry[] {
  return (
    [
      ['top', 'Top', 'place-top'],
      ['center', 'Middle', 'place-middle'],
      ['bottom', 'Bottom', 'place-bottom'],
    ] as const
  ).map(([valign, label, icon]) => ({
    label,
    icon,
    disabled,
    checked: (look.valign ?? 'bottom') === valign,
    run: () => apply({ valign }),
  }));
}
export function turnItems({ look, disabled, apply }: Formatting): MenuEntry[] {
  return turns.map(([turn, label]) => ({
    label,
    disabled,
    checked: (look.turn ?? 0) === turn,
    run: () => apply({ turn }),
  }));
}
export const textStyles = [
  ['bold', 'Bold', 'Mod+B'],
  ['italic', 'Italic', 'Mod+I'],
  ['underline', 'Underline', 'Mod+U'],
  ['strike', 'Strikethrough', ''],
] as const;

/** The whole menu bar. Empty menus and menus without a single working part are left out. */
export function sheetMenus(h: Handlers, f?: Formatting, zoom?: { at: number; set: (n: number) => void }) {
  const pick = (...ids: (CommandId | '-')[]): MenuEntry[] => {
    let divide = false;
    return ids.flatMap((id) => {
      if (id === '-') {
        divide = true;
        return [];
      }
      const handler = h[id];
      if (!handler) return [];
      const key = shortcutOf(id);
      const entry: MenuEntry = {
        label: names[id][0] + (handler.note ? ` (${handler.note})` : ''),
        icon: names[id][1],
        run: handler.run,
        disabled: handler.disabled,
        divide,
        ...(key ? { keys: key } : {}),
      };
      divide = false;
      return [entry];
    });
  };
  const group = (label: string, icon: IconName, items: MenuEntry[], divide = false): MenuEntry[] =>
    items.length ? [{ label, icon, items, divide }] : [];
  const sizes = [70, 80, 90, 100, 120, 150, 200];
  return {
    File: pick(
      'new',
      'open',
      '-',
      'save',
      'replace',
      'checkCopy',
      'export',
      'csv',
      '-',
      'sendTo',
      'addToNote',
      'remind',
      '-',
      'print',
      'fileSettings',
    ),
    Edit: pick(
      'undo',
      'redo',
      '-',
      'edit',
      'copy',
      'pasteFormulas',
      'pasteSpecial',
      '-',
      'bulk',
      'fill',
      'series',
      '-',
      'find',
      'goTo',
      '-',
      'clear',
      'deleteRow',
      'deleteColumn',
      '-',
      'layout',
    ),
    View: [
      ...(zoom
        ? group(
            'Zoom',
            'search',
            sizes.map((n) => ({ label: n + '%', checked: n === zoom.at, run: () => zoom.set(n) })),
          )
        : []),
      ...group('Freeze', 'freeze', pick('freezeRow', 'freezeColumn', 'freezeHere', '-', 'unfreeze'), true),
      ...group('Hide and show', 'hide', pick('hideRow', 'unhideRows', '-', 'hideColumn', 'unhideColumns')),
      ...group(
        'Group',
        'group',
        pick('groupRows', 'ungroupRows', 'foldRows', '-', 'groupColumns', 'ungroupColumns', 'foldColumns'),
      ),
      ...pick('-', 'reading', 'keyboard'),
    ],
    Insert: [
      ...pick(
        'rowAbove',
        'rowBelow',
        'columnLeft',
        'columnRight',
        'rowEnd',
        'columnEnd',
        '-',
        'table',
        'insertChart',
        'insertPicture',
        'bigNumber',
        'link',
        'comment',
        '-',
        'ticks',
        'choices',
        '-',
        'addSheet',
      ),
      ...(f ? group('Function', 'sigma', functionItems(f), true) : []),
    ],
    Format: f
      ? [
          ...group(
            'Text',
            'bold',
            textStyles.map(([key, label, combo]) => ({
              label,
              icon: key,
              disabled: f.disabled,
              checked: !!f.look[key],
              ...(combo ? { keys: keys(combo) } : {}),
              run: () => f.apply({ [key]: !f.look[key] }),
            })),
          ),
          ...group('Number', 'hash', numberItems(f)),
          ...group('Alignment', 'align-left', [...alignItems(f), ...placeItems(f).map((item, i) => ({ ...item, divide: !i }))]),
          {
            label: 'Wrap text',
            icon: 'wrap-text' as const,
            disabled: f.disabled,
            checked: !!f.look.wrap,
            run: () => f.apply({ wrap: !f.look.wrap }),
          },
          ...group('Turn text', 'rotate-left', turnItems(f)),
          ...group(
            'Borders',
            'borders',
            borderKinds.map(([kind, label]) => ({
              label,
              disabled: f.disabled,
              run: () => f.apply(borderStyle(kind, 'thin #000000')),
            })),
          ),
          ...pick('-', 'merge', 'unmerge', '-', 'highlight', 'colourRule', '-', 'copyLook', 'pasteLook'),
          { label: 'Clear formatting', icon: 'clear-format' as const, disabled: f.disabled, run: () => f.apply(cleared) },
        ]
      : [],
    Data: pick(
      'sortUp',
      'sortDown',
      'clearSort',
      'filter',
      'saveView',
      'slicer',
      'original',
      'back',
      '-',
      'clean',
      'split',
      'dedupe',
      '-',
      'checks',
      'names',
      'compare',
      'refreshData',
      'earlier',
      '-',
      'summary',
      'chart',
      '-',
      'audit',
      'trace',
      'calculate',
      '-',
      'protect',
      'unprotect',
      'unlock',
      'lock',
    ),
  };
}

const styleKeys = { b: 'bold', i: 'italic', u: 'underline' } as const;
/** The text style that a key press turns on or off, on both spreadsheet screens. */
export const styleOf = (e: KeyboardEvent) =>
  (e.metaKey || e.ctrlKey) && !e.shiftKey && !e.altKey ? styleKeys[e.key.toLowerCase() as keyof typeof styleKeys] : undefined;
