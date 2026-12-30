import type { DataTable } from '@/bindings/DataTable';
import type { RunResult } from './runner';
import { outcomes } from './outcome';

export function statistics(rows: RunResult[]) {
  const times = rows
    .map((r) => r.elapsed)
    .filter((ms) => Number.isFinite(ms) && ms >= 0)
    .sort((a, b) => a - b);
  const mid = Math.floor(times.length / 2);
  const middle = times.length % 2 ? times[mid]! : ((times[mid - 1] ?? 0) + (times[mid] ?? 0)) / 2;
  const passed = rows.filter((r) => r.ok).length;
  return { passed, failed: rows.length - passed, middle, slowest: times.at(-1) ?? 0 };
}

export function summary(rows: RunResult[]) {
  const { passed, failed, middle, slowest } = statistics(rows);
  return passed + ' passed · ' + failed + ' failed · middle ' + middle + ' ms · slowest ' + slowest + ' ms';
}

// Reports have an allowlist of numbers and fixed words. A request title, server,
// check value, response or diagnostic could contain private data or a formula.
const headers = ['Row', 'Request', 'Result', 'Status', 'Time (ms)', 'Transmission'];
export const transmission = (row: RunResult) => outcomes[row.outcome ?? (row.status ? 'answered' : 'noAnswer')];
const number = (n: number) => String(Number.isFinite(n) && n >= 0 ? n : 0);
export const rowNumber = (r: RunResult) => number(r.sourceRow ?? r.row + 1);
export const groupNames = { request: 'Request', status: 'HTTP status', outcome: 'Transmission' };
export type GroupBy = keyof typeof groupNames;
const http = (row: RunResult) => (row.status ? 'HTTP ' + number(row.status) : 'No HTTP status');
export function groupResults(rows: RunResult[], by: GroupBy) {
  const groups = new Map<string, RunResult[]>();
  for (const row of rows) {
    const label = by === 'request' ? 'Request ' + number(row.index + 1) : by === 'status' ? http(row) : transmission(row);
    const group = groups.get(label);
    if (group) group.push(row);
    else groups.set(label, [row]);
  }
  return Array.from(groups, ([label, items]) => `${label} · ${summary(items)}`);
}

/** A short, editable report. Never include even a shortened server message or a user-supplied title. */
export function reportMarkdown(rows: RunResult[], by: GroupBy, pending: number, total = rows.length) {
  const groups = groupResults(rows, by);
  const lines = ['# API run results', ''];
  if (rows.length < total) lines.push(`Selected: ${rows.length} of ${number(total)} attempts`, '');
  lines.push(summary(rows), '', `Attempts: ${number(total)} · Not started: ${number(pending)}`);
  const uncertain = rows.filter((row) => row.outcome === 'uncertain').length;
  if (uncertain)
    lines.push(
      '',
      `Uncertain writes: ${uncertain}. Some changes may already have been applied. Check the server before repeating them.`,
    );
  lines.push('', '## By ' + groupNames[by], '', ...groups.slice(0, 100).map((group) => '- ' + group));
  if (groups.length > 100) lines.push('', `Showing the first 100 of ${groups.length} groups.`);
  lines.push('', '## Attempts', '');
  // Reserve space for interrupted writes, even if they happened late in a long run.
  let remaining = 1000,
    reserved = uncertain;
  for (const row of rows) {
    if (!remaining) break;
    if (row.outcome === 'uncertain') reserved--;
    else if (remaining <= reserved) continue;
    remaining--;
    const [source, request, result, , time, outcome] = cells(row);
    lines.push(`- Row ${source} · Request ${request} · ${result} · ${outcome} · ${http(row)} · ${time} ms`);
  }
  if (rows.length > 1000)
    lines.push(
      '',
      `Showing 1,000 of ${rows.length} selected attempts, prioritising uncertain writes. Save the table for all attempts.`,
    );
  return lines.join('\n');
}

function cells(r: RunResult) {
  return [
    rowNumber(r),
    number(r.index + 1),
    r.ok ? 'Passed' : 'Failed',
    r.status ? number(r.status) : '',
    number(r.elapsed),
    transmission(r),
  ];
}
export function reportTable(results: RunResult[]): DataTable {
  const rows = results.map((r, i) => ({ sourceRow: i + 2, cells: cells(r) }));
  return {
    sourceName: 'Run results',
    sheetName: 'Run results',
    sourceKind: 'csv',
    availableSheets: [],
    delimiter: ',',
    dateConvention: 'auto',
    encoding: 'utf-8',
    warnings: [],
    headers: [...headers],
    rows,
    columns: headers.map((name, index) => ({
      name,
      index,
      inferred: index === 2 || index === 5 ? 'text' : 'number',
      emptyCount: rows.filter((r) => !r.cells[index]).length,
      hasLeadingZeros: false,
      hasLongDigits: false,
    })),
  };
}

export type ReportFormat = 'csv' | 'xml' | 'html';

export function reportFile(rows: RunResult[], format: ReportFormat) {
  if (format === 'csv') return [headers, ...rows.map(cells)].map((row) => row.join(',')).join('\r\n') + '\r\n';
  if (format === 'xml') {
    const failures = rows.filter((r) => !r.ok).length;
    const cases = rows.map((r) => {
      const name =
        'Row ' +
        rowNumber(r) +
        ' · Request ' +
        number(r.index + 1) +
        ' · ' +
        transmission(r) +
        (r.status ? ' · HTTP ' + number(r.status) : '');
      const failure = r.ok ? '' : '<failure message="Request or check failed"/>';
      return (
        '<testcase classname="Requests" name="' + name + '" time="' + number(r.elapsed / 1000) + '">' + failure + '</testcase>'
      );
    });
    return (
      '<?xml version="1.0" encoding="UTF-8"?>\n<testsuite name="Requests" tests="' +
      rows.length +
      '" failures="' +
      failures +
      '">\n' +
      cases.join('\n') +
      '\n</testsuite>\n'
    );
  }
  const body = rows.map((r) => '<tr><td>' + cells(r).join('</td><td>') + '</td></tr>');
  return (
    '<!doctype html><html lang="en"><meta charset="utf-8"><title>Run results</title>' +
    '<style>body{font:1rem system-ui;max-width:60rem;margin:2rem auto}table{border-collapse:collapse;width:100%}th,td{text-align:left;padding:.45rem;border-bottom:1px solid #aaa}</style>' +
    '<h1>Run results</h1><p>' +
    summary(rows) +
    '</p><table><thead><tr><th>' +
    headers.join('</th><th>') +
    '</th></tr></thead><tbody>' +
    body.join('\n') +
    '</tbody></table></html>\n'
  );
}
