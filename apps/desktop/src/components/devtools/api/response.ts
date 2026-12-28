import type { DataTable } from '@/bindings/DataTable';
import { compactJson, type JsonNode, type JsonRead } from '@/lib/exact_json';

import { fieldSteps } from './path';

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
/** The columns of an answer that is a list of records, or nothing. Quick, unlike the table itself. */
export function tableColumns(doc: JsonRead | null): string[] | null {
  if (!doc?.ok || doc.repeated.length || doc.root.kind !== 'array') return null;
  const records = doc.root.items;
  const keys = new Set<string>();
  for (const row of records) {
    if (row.kind !== 'object') return null;
    for (const [key] of row.entries) keys.add(key);
    if (keys.size > 2000 || keys.size * records.length > 1000000) return null;
  }
  return keys.size ? [...keys] : null;
}
export function asTable(doc: JsonRead | null): DataTable | null {
  const headers = tableColumns(doc);
  if (!headers || !doc?.ok || doc.root.kind !== 'array') return null;
  const records = doc.root.items;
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
