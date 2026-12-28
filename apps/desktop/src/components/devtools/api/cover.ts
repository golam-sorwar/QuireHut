import { isSecretEnvKey, isSecretEnvValue, MASKED_SECRET, maskLogLine } from '@/lib/devtools';
import { compactJson, type JsonNode, type JsonRead } from '@/lib/exact_json';
import { coverSecrets, holdsSecret } from './spelling';

/*
 * What leaves an answer for a note, a table or a spreadsheet is kept in a plain file. So a value that is a secret here, or
 * looks like one, is covered. crates/worker/src/api_table.rs does the same for an answer that is too long for the page.
 */

/** A field called “link” can hide something in a header, but not in an answer. */
const sensitive = (name: string) => isSecretEnvKey(name) || /^authorization$/i.test(name.trim());
const masked: JsonNode = { kind: 'string', value: MASKED_SECRET };
export function coverNode(node: JsonNode, secrets: readonly string[]): JsonNode {
  switch (node.kind) {
    case 'object':
      return {
        kind: 'object',
        entries: node.entries.map(([name, value]) => [
          coverSecrets(name, secrets, MASKED_SECRET),
          sensitive(name) && value.kind !== 'null' ? masked : coverNode(value, secrets),
        ]),
      };
    case 'array':
      return { kind: 'array', items: node.items.map((item) => coverNode(item, secrets)) };
    case 'string':
      if (isSecretEnvValue(node.value)) return masked;
      return { kind: 'string', value: coverSecrets(node.value, secrets, MASKED_SECRET) };
    case 'null':
      return node;
    default:
      return holdsSecret(compactJson(node), secrets) ? masked : node;
  }
}
export function coverDoc(doc: JsonRead | null, secrets: readonly string[]): JsonRead | null {
  return doc?.ok ? { ...doc, root: coverNode(doc.root, secrets) } : doc;
}

const privateKey = /-----BEGIN [A-Z0-9 ]*PRIVATE KEY(?: BLOCK)?-----[^]*?(?:-----END [A-Z0-9 ]*PRIVATE KEY(?: BLOCK)?-----|$)/g;

/** Where each cell of a text with columns stands, row by row. */
function columns(text: string, sign: string): [from: number, to: number][][] {
  const rows: [number, number][][] = [[]];
  let from = 0;
  while (from <= text.length) {
    let to = from;
    while (text[to] === ' ') to++;
    if (text[to] === '"') {
      for (to++; to < text.length; to++)
        if (text[to] === '"') {
          if (text[to + 1] !== '"') break;
          to++;
        }
    }
    while (to < text.length && text[to] !== sign && text[to] !== '\n') to++;
    rows.at(-1)!.push([from, to]);
    if (text[to] === '\n') rows.push([]);
    from = to + 1;
  }
  return rows;
}
const cellText = (cell: string) => {
  const text = cell.trim();
  return /^".*"$/s.test(text) ? text.slice(1, -1).replaceAll('""', '"') : text;
};
function coverColumns(text: string, secrets: readonly string[]) {
  const end = text.indexOf('\n');
  if (end < 0) return text;
  const first = text.slice(0, end);
  const sign = [',', ';', '\t', '|'].map((s) => [s, first.split(s).length] as const).sort((a, b) => b[1] - a[1])[0]!;
  // One column has no sign between its cells. A sentence is no heading.
  if (sign[1] < 2 && !/^\s*"?[\w.-]{1,64}"?\s*$/.test(first)) return text;
  const rows = columns(text, sign[1] < 2 ? '\n' : sign[0]);
  const hidden = rows[0]!.map(([from, to]) => sensitive(cellText(text.slice(from, to))));
  let out = '',
    done = 0;
  for (const [i, row] of rows.entries())
    for (const [column, [from, to]] of row.entries()) {
      const cell = text.slice(from, to);
      const value = cellText(cell);
      if (!value || !((i && hidden[column]) || holdsSecret(value, secrets))) continue;
      out += text.slice(done, from) + (cell.trimStart().startsWith('"') ? '"' + MASKED_SECRET + '"' : MASKED_SECRET);
      done = to;
    }
  return out + text.slice(done);
}
/** Any other text: a table with commas, a page, a log or a part of an answer. */
export function coverText(body: string, secrets: readonly string[]): string {
  const text = body.replace(/\r\n?/g, '\n').replace(privateKey, MASKED_SECRET);
  // A secret can go over several lines, so it is looked for before the text is read line by line.
  return coverColumns(coverSecrets(text, secrets, MASKED_SECRET), secrets)
    .split('\n')
    .map((line) => (holdsSecret(line.trim(), secrets) ? MASKED_SECRET : maskLogLine(line)))
    .join('\n');
}
