import type { DataTable } from '@/lib/data';
import { parse, shownText } from '@/lib/markdown/inline';
import * as tables from '@/lib/markdown/table';
import type { Lines } from '@/lib/markdown/text';
import { noteText } from './write/shapes';

/** The table of a note at the cursor, or else its first one, as it is read and not as it is written. */
export function noteTable(l: Lines, at: number, name: string): DataTable | undefined {
  const { mood } = noteText(l, '\n');
  const here = (line: number) => (l.text[line]?.includes('|') && !mood(line) ? tables.around(l, line) : null);
  let table = here(l.line(Math.min(at, l.length)));
  for (let line = 0; !table && line < l.count; line++) table = here(line);
  if (!table) return;
  const [heads = [], ...rest] = table.rows.map((row) =>
    row.slice(0, table.sides.length).map((c) => shownText(parse(c, true)).trim()),
  );
  const rows = rest.map((cells, i) => ({ sourceRow: i + 2, cells }));
  return {
    sourceName: name,
    sheetName: name,
    sourceKind: 'markdown',
    availableSheets: [],
    headers: heads,
    columns: heads.map((head, index) => {
      const values = rows.map((r) => r.cells[index]!);
      return {
        name: head,
        index,
        inferred: 'text',
        emptyCount: values.filter((v) => !v).length,
        hasLeadingZeros: values.some((v) => /^0\d/.test(v)),
        hasLongDigits: values.some((v) => /^\d{16,}$/.test(v)),
      };
    }),
    rows,
    delimiter: null,
    dateConvention: 'auto',
    encoding: 'utf-8',
    warnings: [],
  };
}
