import {
  isSecretEnvKey,
  isSecretEnvValue,
  isSecretHeaderName,
  isSecretQueryParam,
  MASKED_SECRET,
  maskLogLine,
} from '@/lib/devtools';
import { compactJson, readJson, type JsonNode, type JsonRead } from '@/lib/exact_json';
import { coverSecrets, holdsSecret } from './spelling';

/*
 * What leaves an answer for a note, a table or a spreadsheet is kept in a plain file. So a value that is a secret here, or
 * looks like one, is covered. crates/worker/src/api_table.rs does the same for an answer that is too long for the page.
 */

export function sensitive(name: string): boolean {
  return isSecretEnvKey(name) || isSecretQueryParam(name) || isSecretHeaderName(name) || /^authorization$/i.test(name.trim());
}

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
          privateValue(name) ? MASKED_SECRET : coverSecrets(name, secrets, MASKED_SECRET),
          value.kind !== 'null' && rule(name, scalar(value)) ? masked : coverNode(value, secrets, rule),
        ]),
      };
    case 'array':
      return { kind: 'array', items: node.items.map((item) => coverNode(item, secrets, rule)) };
    case 'string':
      if (privateValue(node.value)) return masked;
      return { kind: 'string', value: coverSecrets(node.value, secrets, MASKED_SECRET) };
    case 'null':
      return node;
    default:
      return holdsSecret(compactJson(node), secrets) ? masked : node;
  }
}
// A table combines keys from different objects. Checking repeated keys in one row misses sparse columns.
export function mergedNames(source: JsonNode, copy: JsonNode, columns = new Map<string, string>()): boolean {
  if (source.kind === 'array' && copy.kind === 'array') {
    const names = new Map<string, string>();
    return source.items.some((row, i) => mergedNames(row, copy.items[i]!, names));
  }
  if (source.kind !== 'object' || copy.kind !== 'object') return false;
  return source.entries.some(([name, value], i) => {
    const [key, cell] = copy.entries[i]!;
    if (columns.has(key) && columns.get(key) !== name) return true;
    columns.set(key, name);
    return (value.kind === 'object' || value.kind === 'array') && mergedNames(value, cell);
  });
}
/** The records of an answer for a table or a spreadsheet. */
export function coverDoc(doc: JsonRead | null, secrets: readonly string[]): JsonRead | null {
  // Tokens and repeated names belong to the original, and masking names can create new duplicates.
  if (!doc?.ok) return null;
  const copy = coverNode(doc.root, secrets, hides);
  return mergedNames(doc.root, copy) ? null : readJson(compactJson(copy));
}

/** Do not fall back to a line-by-line copy of JSON that could not be checked. */
export function coveredAnswer(body: string, doc: JsonRead | null, secrets: readonly string[]) {
  if (doc?.ok) return compactJson(coverNode(doc.root, secrets));
  return /^\s*[{[]/.test(body) ? MASKED_SECRET : coverText(body, secrets);
}

const privateKey = /-----BEGIN [A-Z0-9 ]*PRIVATE KEY(?: BLOCK)?-----[^]*?(?:-----END [A-Z0-9 ]*PRIVATE KEY(?: BLOCK)?-----|$)/g;

/** Only separators outside quoted cells in the first complete record can identify the columns. */
function record(text: string, from: number, signs: string) {
  const cells: [from: number, to: number][] = [];
  let sign = '',
    uncertain = false;
  for (;;) {
    let to = from;
    while (text[to] === ' ') to++;
    const quoted = text[to] === '"';
    if (quoted) {
      for (to++; to < text.length; to++)
        if (text[to] === '"') {
          if (text[to + 1] !== '"') break;
          to++;
        }
      if (to === text.length) uncertain = true;
      else to++;
    }
    while (to < text.length && text[to] !== '\n' && !signs.includes(text[to]!)) {
      if (quoted ? text[to] !== ' ' : text[to] === '"') uncertain = true;
      to++;
    }
    cells.push([from, to]);
    if (to === text.length || text[to] === '\n') return { cells, sign, uncertain, end: to };
    if (sign && sign !== text[to]) uncertain = true;
    sign = text[to]!;
    from = to + 1;
  }
}
const cellText = (cell: string) => {
  const text = cell.trim();
  return /^".*"$/s.test(text) ? text.slice(1, -1).replaceAll('""', '"') : text;
};
// A spreadsheet separator directive is not the header. Leave it in the copy.
const directive = /^[ \n\uFEFF]*"?sep[ \t]*= *([^ "\n])"?[ \t]*\n[ \n\uFEFF]*/i;
function heading(text: string) {
  if (!text.includes('\n')) return;
  const prefix = directive.exec(text);
  const start = prefix ? prefix[0].length : text.search(/[^ \n\uFEFF]/);
  if (start < 0 || start === text.length) return;
  const first = record(text, start, ',;\t|' + (prefix?.[1] ?? ''));
  const hidden = first.cells.map(([from, to]) => {
    const name = cellText(text.slice(from, to)).replace(/:$/, '');
    return sensitive(name) || name.includes(MASKED_SECRET);
  });
  return { start, first, hidden, protect: hidden.includes(true) };
}
/** Without a trusted boundary, a private part can extend to the end of the message. */
function privateForm(text: string) {
  const disposition = /^[ \t]*content-disposition[ \t]*:[ \t]*form-data\b[^\n]*(?:\n[ \t][^\n]*)*/gim;
  for (const [header] of text.matchAll(disposition)) {
    for (const match of header.matchAll(/;\s*name\s*=\s*(?:"((?:\\.|[^"\\])*)"|'([^']*)'|([^;\s]+))/gi)) {
      const name = (match[1] ?? match[2] ?? match[3]!).replace(/\\(.)/g, '$1');
      if (sensitive(name)) return true;
    }
  }
  return false;
}
/** A form or table may itself be a JSON scalar, a captured variable or a pasted request body. */
export function privateFields(text: string): boolean {
  if (!/[\r\n]/.test(text)) return false;
  const lines = text.replace(/\r\n?/g, '\n');
  return privateForm(lines) || !!heading(lines)?.protect;
}
export function privateValue(text: string) {
  return isSecretEnvValue(text) || privateFields(text);
}
function coverColumns(text: string, secrets: readonly string[], labelledKey: boolean) {
  const columns = heading(text);
  if (!columns) return text;
  const { start, first, hidden, protect } = columns;
  if (first.uncertain && protect) return MASKED_SECRET;
  // One column has no sign between its cells. A sentence is no heading.
  if (!first.sign) {
    const name = text.slice(start, first.end);
    if (labelledKey || (!protect && !name.startsWith('"') && !/^[\w.-]{1,64}\s*$/.test(name))) return text;
  }
  let out = '',
    done = 0;
  for (let row = first; ; row = record(text, row.end + 1, first.sign)) {
    const rowStart = row.cells[0]![0];
    // With a broken quote even the next line may belong to the same cell.
    if (protect && row.uncertain) return out + text.slice(done, rowStart) + MASKED_SECRET;
    // A missing or extra cell can put the secret under an ordinary name.
    if (protect && rowStart !== row.end && row.cells.length !== hidden.length) {
      out += text.slice(done, rowStart) + MASKED_SECRET;
      done = row.end;
    } else {
      for (const [column, [from, to]] of row.cells.entries()) {
        const cell = text.slice(from, to);
        const value = cellText(cell);
        if (!value || !((row !== first && hidden[column]) || privateValue(value) || holdsSecret(value, secrets))) continue;
        out += text.slice(done, from) + (cell.trimStart().startsWith('"') ? '"' + MASKED_SECRET + '"' : MASKED_SECRET);
        done = to;
      }
    }
    if (row.end >= text.length - 1) return out + text.slice(done);
  }
}
/** Any other text: a table with commas, a page, a log or a part of an answer. */
export function coverText(body: string, secrets: readonly string[]): string {
  const lines = body.replace(/\r\n?/g, '\n');
  if (privateForm(lines)) return MASKED_SECRET;
  // A labelled private key has its own end marker. Other sensitive headings cover all following rows.
  const labelledKey = /^key:\n-----BEGIN [A-Z0-9 ]*PRIVATE KEY(?: BLOCK)?-----/.test(lines);
  const text = lines.replace(privateKey, MASKED_SECRET);
  // A secret can go over several lines, so it is looked for before the text is read line by line.
  const clean = coverSecrets(text, secrets, MASKED_SECRET);
  if (clean !== text && directive.test(text) && !directive.test(clean)) return MASKED_SECRET;
  return coverColumns(clean, secrets, labelledKey)
    .split('\n')
    .map((line) => (holdsSecret(line.trim(), secrets) ? MASKED_SECRET : maskLogLine(line)))
    .join('\n');
}
