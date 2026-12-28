import type { NoteFile } from '@/bindings/NoteFile';
import type { Reminder } from '@/bindings/Reminder';
import type { WorkbookSummary } from '@/bindings/WorkbookSummary';
import type { SheetContent } from '@/bindings/SheetContent';
import type { SheetSelection } from '@/bindings/SheetSelection';

export const note: NoteFile = {
  id: 'n1',
  title: 'Next meeting',
  tags: ['work'],
  pinned: false,
  links: [],
  text: 'Bring the forms.',
  revision: 'r1',
  modified: 1798329600000,
};

export const reminder: Reminder = {
  id: 'r1',
  title: 'Bring forms',
  date: '2027-01-31',
  time: null,
  zone: 'Europe/Dublin',
  repeat: 'monthly',
  note: 'n1',
  state: 'waiting',
  laterUntil: null,
  shown: [],
};

export const book: WorkbookSummary = {
  name: 'orders.xlsx',
  kind: 'xlsx',
  sheets: [
    { name: 'Orders', hidden: false, rows: 4, columns: 2 },
    { name: 'Archive', hidden: true, rows: 0, columns: 0 },
  ],
  notices: [],
};
export const sheet: SheetContent = {
  name: 'Orders',
  rows: [
    { row: 1, cells: [{ column: 1, text: 'Orders', raw: 'Orders', kind: 'text', formula: null, look: 0, doubtful: false }] },
    {
      row: 3,
      cells: ['Order', 'Total'].map((text, i) => ({
        column: i + 1,
        text,
        raw: text,
        kind: 'text',
        formula: null,
        look: 0,
        doubtful: false,
      })),
    },
    {
      row: 4,
      cells: [
        { column: 1, text: '000127', raw: '000127', kind: 'text', formula: null, look: 0, doubtful: false },
        { column: 2, text: '', raw: '', kind: 'number', formula: 'SUM(C4:D4)', look: 0, doubtful: true },
      ],
    },
  ],
  encoding: 'UTF-8',
  delimiter: null,
  dateConvention: '1900',
  merged: [[1, 1, 1, 2]],
  widths: [134, 108],
  hiddenRows: [],
  hiddenColumns: [],
  frozenRows: 1,
  frozenColumns: 0,
  heading: 3,
  looks: [
    {
      font: 'Arial',
      size: 12,
      bold: false,
      italic: false,
      colour: null,
      fill: null,
      align: 'left',
      underline: false,
      strike: false,
      valign: 'bottom',
      wrap: false,
      turn: 0,
      edges: [null, null, null, null],
    },
  ],
  notices: [],
};
export const selection: SheetSelection = {
  sheet: 'Orders',
  firstRow: 3,
  lastRow: 4,
  firstColumn: 1,
  lastColumn: 2,
  heading: 3,
  includeHidden: false,
  includeFiltered: false,
};
