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

/**
 * A web page to look at, in which nothing runs, loads or leads elsewhere. What could do so is taken out here, and the frame and its
 * policy refuse the rest, such as a picture named in a style.
 */
export function stillPage(html: string) {
  const page = new DOMParser().parseFromString(html, 'text/html');
  page.querySelectorAll('script, noscript, link, base, meta, iframe, frame, object, embed, source').forEach((el) => el.remove());
  for (const el of page.querySelectorAll('*'))
    for (const { name, value } of [...el.attributes])
      if (
        /^on|^srcset$|href$|action$|^ping$/i.test(name) ||
        (/^(?:src|poster|background)$/i.test(name) && !/^\s*data:image\//i.test(value))
      )
        el.removeAttribute(name);
  const policy = "default-src 'none'; style-src 'unsafe-inline'; img-src data:";
  return `<!doctype html><meta http-equiv="Content-Security-Policy" content="${policy}">` + page.documentElement.outerHTML;
}
