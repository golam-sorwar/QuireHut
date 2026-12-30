import { columnName } from '@/components/grid/grid';

export interface InspectionRow {
  row: number;
  source: number;
  cells?: [string, string, string | null][];
  styles: [string, number, boolean?][];
}
export type ReadCells = (rows: number[], columns: number[]) => Promise<InspectionRow[] | undefined>;

export function numericValue(kind: string, raw: string) {
  if (kind !== 'number' || raw.length > 128 || !/^[+-]?(?:\d+(?:\.\d*)?|\.\d+)(?:e[+-]?\d+)?$/i.test(raw.trim())) return;
  const n = Number(raw);
  if (Number.isFinite(n)) return n;
}

type Finding = 'errors' | 'doubtful' | 'spaces' | 'empty' | 'repeats' | 'codes' | 'blankResult';
function stats(column: number, source: number) {
  return {
    column,
    letter: columnName(source),
    distinct: 0,
    formulas: 0,
    numbers: 0,
    text: 0,
    dates: 0,
    booleans: 0,
    min: Infinity,
    max: -Infinity,
    examples: {} as Partial<Record<Finding, { row: number; source: number; count: number }>>,
  };
}

/** The view supplies row positions; only the source addresses belong on the report. */
export async function audit(
  scope: { rows: number; heading: number; sourceColumns: number[] },
  selected: number,
  read: ReadCells,
  progress: (done: number) => boolean,
) {
  const total = Math.max(0, scope.rows - scope.heading);
  const width = scope.sourceColumns.length;
  const columns = width > 64 ? [selected] : scope.sourceColumns.map((_, i) => i + 1);
  if (!columns.length || columns.some((c) => !scope.sourceColumns[c - 1])) throw Error('Choose a visible column.');
  const count = Math.min(total, Math.floor(50_000 / columns.length));
  const batch = Math.min(256, Math.floor(1024 / columns.length));
  const report = columns.map((c) => stats(c, scope.sourceColumns[c - 1]!));
  const seen = columns.map(() => new Set<string>());
  let size = 0;
  for (let done = 0; done < count; done += batch) {
    const rows = Array.from({ length: Math.min(batch, count - done) }, (_, i) => scope.heading + done + i + 1);
    const data = await read(rows, columns);
    if (!progress(done + rows.length)) return;
    if (!data || data.length !== rows.length) throw Error('The view changed. Check the workbook again.');
    for (const [index, row] of data.entries()) {
      if (row.row !== rows[index] || row.cells?.length !== columns.length || row.styles.length !== columns.length)
        throw Error('Some cells could not be checked. Try a smaller view.');
      for (const [i, [kind, raw, formula]] of row.cells.entries()) {
        const stat = report[i]!;
        const note = (what: Finding) => {
          const first = (stat.examples[what] ??= { row: row.row, source: row.source, count: 0 });
          first.count++;
        };
        if (formula !== null) {
          stat.formulas++;
          if (row.styles[i]?.[2] || (!raw && kind !== 'text')) {
            note('doubtful');
            continue;
          }
          if (!raw) {
            note('blankResult');
            continue;
          }
        }
        if (kind === 'error') note('errors');
        else if (!raw) note('empty');
        else {
          size += raw.length;
          if (size > 4_000_000) throw Error('Too much text to check at once. Filter the rows first.');
          const key = kind + ':' + raw;
          if (seen[i]!.has(key)) note('repeats');
          else seen[i]!.add(key);
          stat.distinct = seen[i]!.size;
          const n = numericValue(kind, raw);
          if (n !== undefined) {
            stat.numbers++;
            stat.min = Math.min(stat.min, n);
            stat.max = Math.max(stat.max, n);
          } else if (kind === 'date') stat.dates++;
          else if (kind === 'boolean') stat.booleans++;
          else if (kind === 'text') {
            stat.text++;
            if (formula === null && raw.trim() !== raw) note('spaces');
            if (/^0\d+$/.test(raw.trim())) note('codes');
          }
        }
      }
    }
  }
  return { report, count, total };
}
