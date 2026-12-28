import { isSecretEnvKey, isSecretEnvValue, MASKED_SECRET, maskLogLine } from '@/lib/devtools';
import { compactJson, type JsonNode, type JsonRead } from '@/lib/exact_json';
import { sensitive } from './credentials';
import { coverSecrets, holdsSecret } from './spelling';

/*
 * What leaves an answer for a note, a table or a spreadsheet is kept in a plain file. So a value that is a secret here, or
 * looks like one, is covered. crates/worker/src/api_table.rs does the same for an answer that is too long for the page.
 */

/** Names that stand for a secret in a request, but for an ordinary thing in most answers. */
const everyday = /^(?:keys?|tickets?|seed|license|certificate|basic|confirm|api)$/i;
/** Whether what a field or a column holds is covered for its name. */
type Rule = (name: string, value: string) => boolean;
/**
 * The rule for a table. A product code or the state of an order stays, unless it is as long as a key. A note is stricter,
 * because nobody works with its values.
 */
export const hides: Rule = (name, value) => {
  const text = name.trim();
  if (/^authorization$/i.test(text)) return true;
  if (!isSecretEnvKey(text)) return false;
  const words = text.replace(/([a-z\d])(?=[A-Z])/g, '$1_').split(/[^\p{L}\d]+/u);
  const others = words.filter((word) => !/^(?:code|state)s?$/i.test(word)).join('_');
  return (isSecretEnvKey(others) && !everyday.test(text)) || /^\S{16,}$/.test(value.trim());
};
const masked: JsonNode = { kind: 'string', value: MASKED_SECRET };
/** A field that holds others has no value of its own. */
const scalar = (node: JsonNode) =>
  node.kind === 'string' ? node.value : node.kind === 'object' || node.kind === 'array' ? '' : compactJson(node);
export function coverNode(node: JsonNode, secrets: readonly string[], rule: Rule = sensitive): JsonNode {
  switch (node.kind) {
    case 'object':
      return {
        kind: 'object',
        entries: node.entries.map(([name, value]) => [
          coverSecrets(name, secrets, MASKED_SECRET),
          value.kind !== 'null' && rule(name, scalar(value)) ? masked : coverNode(value, secrets, rule),
        ]),
      };
    case 'array':
      return { kind: 'array', items: node.items.map((item) => coverNode(item, secrets, rule)) };
    case 'string':
      if (isSecretEnvValue(node.value)) return masked;
      return { kind: 'string', value: coverSecrets(node.value, secrets, MASKED_SECRET) };
    case 'null':
      return node;
    default:
      return holdsSecret(compactJson(node), secrets) ? masked : node;
  }
}
/** The records of an answer for a table or a spreadsheet. */
export function coverDoc(doc: JsonRead | null, secrets: readonly string[]): JsonRead | null {
  return doc?.ok ? { ...doc, root: coverNode(doc.root, secrets, hides) } : doc;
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
