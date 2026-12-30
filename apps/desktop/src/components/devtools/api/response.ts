import type { DataTable } from '@/bindings/DataTable';
import type { DataCellType } from '@/bindings/DataCellType';
import { isSecretEnvValue } from '@/lib/devtools';
import { compactJson, type JsonNode, type JsonRead } from '@/lib/exact_json';
import { sheetValue } from '@/lib/studio/sheet';

import { fieldPath, fieldSteps } from './path';
import { sensitive } from './credentials';
import { holdsSecret } from './spelling';

/** Something an answer can be compared with. */
export type Other = { label: string; status: number; body: string };

const field = (v: JsonNode) => (v.kind === 'string' ? v.value : compactJson(v));
export function atPath(root: JsonNode, path: string) {
  if (!path.trim()) return root;
  let at: JsonNode | undefined = root;
  for (const part of fieldSteps(path.trim())) {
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
/** Both spreadsheet routes need records with unique names, even when the page cannot hold the table. */
export function recordRows(doc: JsonRead | null) {
  if (!doc?.ok || doc.repeated.length || doc.root.kind !== 'array') return null;
  const records = doc.root.items;
  return records.every((row) => row.kind === 'object') && records.some((row) => row.entries.length) ? records : null;
}
/** The columns of an answer that fits on the page. Quick, unlike the table itself. */
export function tableColumns(doc: JsonRead | null): string[] | null {
  const records = recordRows(doc);
  if (!records) return null;
  const keys = new Set<string>();
  for (const row of records) {
    for (const [key] of row.entries) keys.add(key);
    if (keys.size > 2000 || keys.size * records.length > 1000000) return null;
  }
  return [...keys];
}

/** Look through envelopes, not through each separate row. Never detach a list
 * from a parent whose name would cover all its descendants. */
export function recordLists(doc: JsonRead | null, secrets: readonly string[]) {
  const lists = new Map<string, JsonRead & { ok: true }>();
  if (!doc?.ok || doc.repeated.length) return lists;
  const path: string[] = [];
  function visit(node: JsonNode) {
    if (lists.size >= 100) return;
    if (node.kind === 'array') {
      const list = { ok: true as const, root: node, repeated: [], tokens: [] };
      if (tableColumns(list)) lists.set(fieldPath(path), list);
    } else if (node.kind === 'object') {
      for (const [name, child] of node.entries) {
        if (child.kind !== 'array' && child.kind !== 'object') continue;
        if (sensitive(name) || holdsSecret(name, secrets) || isSecretEnvValue(name)) continue;
        path.push(name);
        visit(child);
        path.pop();
      }
    }
  }
  visit(doc.root);
  return lists;
}

function cellType(node: JsonNode): DataCellType {
  if (node.kind === 'boolean') return 'boolean';
  if (node.kind !== 'number' || node.text.replace(/\D/g, '').length > 15 || !Number.isFinite(Number(node.text))) return 'text';
  return /[.eE]/.test(node.text) ? 'decimal' : 'number';
}
export function asTable(doc: JsonRead | null, editable = false): (DataTable & { kinds?: string[][] }) | null {
  const headers = tableColumns(doc);
  if (!headers || !doc?.ok || doc.root.kind !== 'array') return null;
  const records = doc.root.items;
  const kinds: string[][] | undefined =
    editable && records.length < 1000 && headers.length <= 52 && (records.length + 1) * headers.length <= 10000 ? [] : undefined;
  const types = new Map<string, DataCellType>();
  const rows = records.map((r, i) => {
    const cells = new Map(r.kind === 'object' ? r.entries : []);
    for (const [key, node] of cells) {
      const old = types.get(key),
        next = cellType(node);
      if (!old || old === next) types.set(key, next);
      else if ((old === 'number' || old === 'decimal') && node.kind === 'number' && next !== 'text') types.set(key, 'decimal');
      else types.set(key, 'text');
    }
    kinds?.push(headers.map((k) => cells.get(k)?.kind ?? 'missing'));
    return {
      sourceRow: i + 2,
      cells: headers.map((key) => {
        const node = cells.get(key);
        const value = node ? field(node) : '';
        return kinds ? sheetValue(node?.kind ?? 'missing', value, !cells.size) : value;
      }),
    };
  });
  return {
    ...(kinds && { kinds }),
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
        inferred: types.get(name) ?? 'text',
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

/** Elements that run, load or lead elsewhere, or whose text a second reading could take for something else. */
const active =
  'script, noscript, template, link, base, meta, iframe, frame, frameset, object, embed, source, track, noembed, noframes, xmp, plaintext';
/** The parts of a drawing that only draw. Others can change a link while the page is shown. */
const drawn =
  /^(?:svg|a|g|defs|title|desc|path|rect|circle|ellipse|line|polyline|polygon|text|tspan|stop|linearGradient|radialGradient|clipPath|mask)$/;
/**
 * A web page to look at, in which nothing runs, loads or leads elsewhere. What could do so is taken out here, and the frame and its
 * policy refuse the rest, such as a picture named in a style.
 */
export function stillPage(html: string) {
  const page = new DOMParser().parseFromString(html, 'text/html');
  page.querySelectorAll(active).forEach((el) => el.remove());
  for (const el of page.querySelectorAll('*'))
    if (el.namespaceURI !== 'http://www.w3.org/1999/xhtml' && !drawn.test(el.localName)) el.remove();
  // A form sends itself to the page it is on. As a plain box it looks the same.
  for (const form of page.querySelectorAll('form')) {
    const box = page.createElement('div');
    for (const item of form.attributes) box.setAttributeNode(item.cloneNode() as Attr);
    box.append(...form.childNodes);
    form.replaceWith(box);
  }
  for (const el of page.querySelectorAll('*'))
    for (const { name, value } of [...el.attributes])
      if (
        /^on|^srcset$|href$|action$|^ping$|^target$/i.test(name) ||
        (/^(?:src|poster|background)$/i.test(name) && !/^\s*data:image\//i.test(value))
      )
        el.removeAttribute(name);
  const policy = "default-src 'none'; style-src 'unsafe-inline'; img-src data:";
  // The frame may not open a window, so a link that got through all of this leads nowhere and the page stays.
  const start = `<!doctype html><meta http-equiv="Content-Security-Policy" content="${policy}"><base target="_blank">`;
  return start + page.documentElement.outerHTML;
}

/** What a status means, in a few words. */
export const statusWords: Record<number, string> = {
  100: 'Continue',
  101: 'Switching protocols',
  203: 'Non-authoritative information',
  205: 'Reset content',
  206: 'Partial content',
  207: 'Multi-status',
  300: 'Multiple choices',
  303: 'See other',
  307: 'Temporary redirect',
  308: 'Permanent redirect',
  402: 'Payment required',
  406: 'Not acceptable',
  408: 'Request timeout',
  410: 'Gone',
  412: 'Precondition failed',
  413: 'Content too large',
  415: 'Unsupported media type',
  418: "I'm a teapot",
  423: 'Locked',
  501: 'Not implemented',
  504: 'Gateway timeout',
  505: 'HTTP version not supported',
  200: 'OK',
  201: 'Created',
  202: 'Accepted',
  204: 'No content',
  301: 'Moved',
  302: 'Found',
  304: 'Unchanged',
  400: 'Bad request',
  401: 'Unauthorized',
  403: 'Forbidden',
  404: 'Not found',
  405: 'Method not allowed',
  409: 'Conflict',
  422: 'Unprocessable',
  429: 'Too many requests',
  500: 'Server error',
  502: 'Bad gateway',
  503: 'Unavailable',
};
