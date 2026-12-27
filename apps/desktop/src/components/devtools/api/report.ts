import type { DataTable } from '@/bindings/DataTable';
import type { RunResult } from './runner';

export function statistics(rows: RunResult[]) {
  const times = rows.map((r) => r.elapsed).sort((a, b) => a - b);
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
const headers = ['Row', 'Request', 'Result', 'Status', 'Time (ms)'];
const number = (n: number) => String(Number.isFinite(n) && n >= 0 ? n : 0);
function cells(r: RunResult) {
  return [
    number(r.row + 1),
    number(r.index + 1),
    r.ok ? 'Passed' : 'Failed',
    r.status ? number(r.status) : '',
    number(r.elapsed),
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
      inferred: index === 2 ? 'text' : 'number',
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
      const name = 'Row ' + number(r.row + 1) + ' · Request ' + number(r.index + 1);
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
