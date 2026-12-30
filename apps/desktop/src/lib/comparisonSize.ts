import type { DataTable, ReconcileOptions, ReconcileReport } from './data';

// The worker reads one JSON frame at a time (protocol::JSON_LIMIT).
const messageLimit = 64 << 20;
// Paged reports stay with the worker (tools::REPORT_LIMIT).
const reportLimit = 256 << 20;
const encoder = new TextEncoder();
const bytes = (value: unknown) => encoder.encode(JSON.stringify(value)).length;

type Comparison = { leftTable: DataTable; rightTable: DataTable; options: ReconcileOptions; comparison?: string };
type Export = { format: string; report: ReconcileReport };

/** Plain words for the work ahead, shown while the size is checked. The comparison itself,
 * not this count, decides whether it fits, so the words never promise a time. */
export function compareWork(leftTable: DataTable, rightTable: DataTable): string {
  return rowsWork(leftTable.rows.length + rightTable.rows.length);
}

/** The same plain words for one list of rows, such as an export of a whole table. */
export function rowsWork(rows: number): string {
  const pace = rows >= 100_000 ? ' · may take a minute' : rows >= 10_000 ? ' · may take a moment' : '';
  return `about ${rows.toLocaleString()} rows${pace}`;
}

/** Count the rows in pieces, leaving the brackets in the original message. For an export only
 * the broker knows the destination and original file paths, so count the minimum envelope. */
export async function comparisonFits(job: Comparison | Export, signal: AbortSignal, limit = messageLimit): Promise<boolean> {
  if (signal.aborted) return false;
  const resultLimit = 'comparison' in job && job.comparison ? reportLimit : limit;
  let request: number;
  let reply = 0;
  const lists: { items: DataTable['rows'] | ReconcileReport['entries']; key: number; columns: number[] }[] = [];
  if ('report' in job) {
    const params = { format: job.format, report: { ...job.report, entries: [] } };
    request = bytes({ ask: 'runTool', kind: 'data.export', inputs: [], params, out: '' });
    lists.push({ items: job.report.entries, key: -1, columns: [] });
  } else {
    const { leftTable, rightTable, options } = job;
    const params = {
      comparison: job.comparison,
      options,
      leftOptions: {},
      rightOptions: {},
      leftTable: { ...leftTable, rows: [] },
      rightTable: { ...rightTable, rows: [] },
    };
    request = bytes({ ask: 'runTool', kind: 'data.reconcile', inputs: [], params, out: null });

    // Every distinct value of any one exact key needs at least one entry. Never guess how
    // many dates, phone numbers or normalized keys will collapse into one group.
    const exact = options.mappings.find((m) => m.isKey && !m.isDate && !(m.isPhone && options.normalizePhone));
    for (const side of ['left', 'right'] as const) {
      const table = side === 'left' ? leftTable : rightTable;
      const key = exact && !options.trim && !options.ignoreCase ? table.headers.indexOf(exact[side]) : -1;
      // The report keeps a location and one value per distinct heading for every source row.
      let row = 54 + (table.sheetName?.length ?? 0);
      const columns = new Map<string, number>();
      table.headers.forEach((heading, i) => {
        if (columns.has(heading)) return;
        columns.set(heading, i);
        row += bytes(heading) + 4;
      });
      lists.push({ items: table.rows, key, columns: [...columns.values()] });
      reply += row * table.rows.length;
    }
  }
  if (request > limit || reply > resultLimit) return false;

  // Keep no key index for ordinary tables. Extra cell text and differences are checked by
  // the worker too, where the actual groups (including normalized keys) are known.
  const total = lists.reduce((sum, { items }) => sum + items.length, 0);
  const seen = reply + total * 200 > resultLimit ? new Set<string>() : null;
  let start = performance.now();
  for (const { items, key, columns } of lists) {
    for (let i = 0; i < items.length;) {
      if (performance.now() - start >= 8) {
        await new Promise((resolve) => setTimeout(resolve, 0));
        start = performance.now();
      }
      if (signal.aborted) return false;
      // A few very long cells can outweigh thousands of ordinary rows.
      let end = i;
      let text = 0;
      while (end < items.length && end - i < 256 && text < 256 * 1024) {
        const item = items[end++]!;
        if ('cells' in item) {
          if (key >= 0) seen?.add(item.cells[key] ?? '');
          for (const column of columns) reply += item.cells[column]?.length ?? 0;
          for (const cell of item.cells) text += cell.length;
          for (const formula of item.formulas ?? []) text += formula?.length ?? 0;
        }
      }
      // Even an entry without any row data takes over 200 bytes in the worker's reply.
      if (reply + (seen?.size ?? 0) * 200 > resultLimit || request + text > limit) return false;
      request += bytes(items.slice(i, end)) - 2 + (i ? 1 : 0);
      if (request > limit) return false;
      i = end;
    }
  }
  return true;
}
