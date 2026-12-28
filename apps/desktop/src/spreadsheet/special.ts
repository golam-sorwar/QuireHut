import { valueOf } from './tidy';
import { moved, type Edit, type Style } from './edit';

export const parts = {
  values: 'Values only',
  all: 'Formulas and formatting',
  formulas: 'Formulas only',
  format: 'Formatting only',
  widths: 'Column widths',
} as const;
export type Part = keyof typeof parts;
/** What was copied: where it stood in the file, and what each cell holds. */
export interface Copied {
  address: string;
  /** The columns in the file. Hidden ones can lie between them. */
  columns: number[];
  widths: number[];
  rows: { source: number; cells: { kind: string; raw: string; formula: string | null; style: Style }[] }[];
}
/** Everything a cell can lose when it gets the look of another one. */
export const bare: Style = {
  bold: false,
  italic: false,
  underline: false,
  strike: false,
  fill: 'none',
  colour: 'auto',
  wrap: false,
  turn: 0,
  tick: false,
  borderTop: 'none',
  borderRight: 'none',
  borderBottom: 'none',
  borderLeft: 'none',
};
/** The number format that shows a value as this text. Nothing when the text needs a format that can't be chosen here. */
export function formatOf(kind: string, raw: string, text: string): Style {
  if (kind === 'date') return { format: 'date' };
  if (kind !== 'number' || !raw) return {};
  if (text === raw) return { format: 'general' };
  const [, symbol, digits, places, percent] = /^-?([$€£¥]?)-?(\d{1,3}(?:,\d{3})*|\d+)(?:\.(\d+))?(%?)$/.exec(text) ?? [];
  if (!digits || (symbol && percent)) return {};
  const decimals = places?.length ?? 0;
  if (decimals > 10) return {};
  if (percent) return { format: 'percent', decimals };
  if (symbol) return { format: 'currency', decimals, symbol };
  // A large number without its comma has another format, and many decimals are a long number without a format.
  return decimals <= 4 && (digits.includes(',') || (Math.abs(Number(raw)) < 1000 && decimals))
    ? { format: 'number', decimals }
    : {};
}
/** The edits that put one part of the copied cells at another place. */
export function special(
  from: Copied,
  /** The first cell in the grid, and the rows and columns of the file for the cells from there on. */
  at: { row: number; column: number; rows: number[]; columns: number[] },
  part: Exclude<Part, 'widths'>,
  turned: boolean,
): Edit[] {
  const edits: Edit[] = [];
  from.rows.forEach((row, i) =>
    row.cells.forEach((cell, j) => {
      const [down, right] = turned ? [j, i] : [i, j];
      const edit: Edit = { row: at.row + down, column: at.column + right };
      const withFormula = cell.formula && (part === 'formulas' || part === 'all');
      if (withFormula && turned) throw Error('Cells with formulas can’t be turned. Paste their values instead.');
      if (withFormula)
        Object.assign(edit, {
          kind: 'formula',
          value: moved('=' + cell.formula!.replace(/^=/, ''), at.rows[down]! - row.source, at.columns[right]! - from.columns[j]!),
        });
      else if (part !== 'format') Object.assign(edit, valueOf(cell.kind, cell.raw));
      if (part === 'format' || part === 'all') edit.style = { ...bare, ...cell.style };
      edits.push(edit);
    }),
  );
  return edits.sort((a, b) => a.row - b.row || a.column - b.column);
}
