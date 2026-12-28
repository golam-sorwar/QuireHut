import type { DataTable } from '@/bindings/DataTable';
import { compactJson, type JsonNode, type JsonRead } from '@/lib/exact_json';

/** Something an answer can be compared with. */
export type Other = { label: string; status: number; body: string };

const field = (v: JsonNode) => (v.kind === 'string' ? v.value : compactJson(v));
export function atPath(root: JsonNode, path: string) {
  if (!path.trim()) return root;
  let at: JsonNode | undefined = root;
  for (const part of path.trim().split('.')) {
    if (at?.kind === 'object') at = at.entries.find(([name]) => name === part)?.[1];
    else if (at?.kind === 'array' && /^\d+$/.test(part)) at = at.items[Number(part)];
    else return undefined;
  }
  return at;
}
export function checkField(root: JsonNode, path: string, expected: string) {
  const at = atPath(root, path);
  return !!at && field(at) === expected;
}
export function asTable(doc: JsonRead | null): DataTable | null {
  if (!doc?.ok || doc.repeated.length || doc.root.kind !== 'array' || !doc.root.items.length) return null;
  const records = doc.root.items;
  const keys = new Set<string>();
  for (const row of records) {
    if (row.kind !== 'object') return null;
    for (const [key] of row.entries) keys.add(key);
    if (keys.size > 2000 || keys.size * records.length > 1000000) return null;
  }
  if (!keys.size) return null;
  const headers = [...keys];
  const rows = records.map((r, i) => {
    const cells = new Map(r.kind === 'object' ? r.entries : []);
    return { sourceRow: i + 2, cells: headers.map((k) => (cells.has(k) ? field(cells.get(k)!) : '')) };
  });
  return {
    sourceName: 'API response',
    sheetName: 'API response',
    sourceKind: 'json',
    availableSheets: [],
    headers,
    columns: headers.map((name, index) => {
      const values = rows.map((r) => r.cells[index]!);
      return {
        name,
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
