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
  row: number;
  column: number;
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
  borderTop: 'none',
  borderRight: 'none',
  borderBottom: 'none',
  borderLeft: 'none',
};
/** The edits that put one part of the copied cells at another place. */
export function special(
  from: Copied,
  at: { row: number; column: number; source: { r: number; c: number } },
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
          value: moved('=' + cell.formula!.replace(/^=/, ''), at.source.r + down - row.source, at.source.c - from.column),
        });
      else if (part !== 'format') Object.assign(edit, valueOf(cell.kind, cell.raw));
      if (part === 'format' || part === 'all') edit.style = { ...bare, ...cell.style };
      edits.push(edit);
    }),
  );
  return edits.sort((a, b) => a.row - b.row || a.column - b.column);
}
