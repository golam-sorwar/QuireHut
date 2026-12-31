import { locateJsonError } from '../exact_json';
import { bytes } from './document';

export const sectionLimit = 1 << 20;
export interface LineChunk {
  section: string;
  last: boolean;
  /** One JSON document, and not a value on each line. */
  whole?: boolean;
}
export interface LineCounts {
  lines: number;
  rejected: number;
  numbers: number[];
  tooLong: boolean;
}

/** One worker per inspection. Keep counts and a bounded unfinished line, never a list of values. */
export function lineCounter() {
  let lines = 0,
    rejected = 0,
    tail = '';
  const numbers: number[] = [];
  return ({ section, last }: LineChunk): LineCounts => {
    // The native text reader also breaks at a lone CR. JSON Lines only breaks at LF.
    const text = tail + section;
    let start = 0;
    while (start < text.length) {
      const lf = text.indexOf('\n', start);
      const line = text.slice(start, lf < 0 ? text.length : lf);
      if (start === 0 && tail && bytes(line) > sectionLimit) return { lines, rejected, numbers, tooLong: true };
      if (lf < 0 && !last) break;
      lines++;
      if (locateJsonError(line)) {
        rejected++;
        if (numbers.length < 50) numbers.push(lines);
      }
      start = lf < 0 ? text.length : lf + 1;
    }
    tail = text.slice(start);
    return { lines, rejected, numbers, tooLong: false };
  };
}

export interface DocumentCounts {
  /** Items of the outer list, or the one value that is not a list. */
  records: number;
  values: number;
  objects: number;
  arrays: number;
  depth: number;
  line: number;
  /** The first problem. Nothing after it can be read. */
  error: string;
}
const deepest = 256;
const enum Want {
  Value,
  ItemOrEnd,
  KeyOrEnd,
  Key,
  Colon,
  CommaOrEnd,
  Nothing,
}
/** Letters of a string that need no further look. */
const plain = /[^"\\\x00-\x1f]+/y;
const space = (c: number) => c === 32 || c === 10 || c === 13 || c === 9;

/** Checks one JSON document that arrives in sections. Keeps the open brackets and an unfinished word, never a value. */
export function documentCounter() {
  const counts: DocumentCounts = { records: 0, values: 0, objects: 0, arrays: 0, depth: 0, line: 1, error: '' };
  /** Whether each open bracket is a list. */
  const open: boolean[] = [];
  let want = Want.Value,
    word = '',
    inside = false,
    /** Letters of an escape still to come: -1 for the letter after the backslash, else hexadecimal digits. */
    escape = 0,
    afterCr = false,
    /** Letters before this section on the same line. */
    before = 0;

  return ({ section: text, last }: LineChunk): DocumentCounts => {
    if (counts.error) return { ...counts };
    let at = 0,
      lineStart = -before;
    const fail = (message: string, where = at) => {
      counts.error = `Line ${counts.line}, column ${where - lineStart + 1}: ${message}`;
      return { ...counts };
    };
    const ended = () => {
      want = open.length ? Want.CommaOrEnd : Want.Nothing;
    };
    const began = () => {
      counts.values++;
      if (!open.length || (open.length === 1 && open[0])) counts.records++;
    };
    while (at < text.length) {
      const c = text.charCodeAt(at);
      if (inside) {
        if (escape < 0) {
          if (c === 117) escape = 4;
          else if ('"\\/bfnrt'.includes(text[at]!)) escape = 0;
          else return fail('Invalid escape character');
        } else if (escape > 0) {
          if (!/[0-9a-fA-F]/.test(text[at]!)) return fail('Invalid Unicode escape digit');
          escape--;
        } else if (c === 34) {
          inside = false;
          if (want !== Want.Colon) ended();
        } else if (c === 92) escape = -1;
        else if (c < 32) return fail('Unescaped control character in string');
        else {
          plain.lastIndex = at;
          plain.test(text);
          at = plain.lastIndex;
          continue;
        }
        at++;
        continue;
      }
      if (word || c === 45 || (c >= 48 && c <= 57) || (c >= 97 && c <= 122)) {
        const start = at;
        while (at < text.length && /[\w+.-]/.test(text[at]!)) at++;
        if (!word && want !== Want.Value && want !== Want.ItemOrEnd) return fail(expected(want), start);
        word += text.slice(start, at);
        if (word.length > sectionLimit) return fail('This number is too long', start);
        if (at === text.length && !last) break;
        if (!/^(?:true|false|null|-?(?:0|[1-9]\d*)(?:\.\d+)?(?:[eE][+-]?\d+)?)$/.test(word))
          return fail('Expected a number, true, false or null', at - word.length);
        word = '';
        began();
        ended();
        continue;
      }
      if (space(c)) {
        at++;
        // A line can end with CR and LF, even when a section ends between them.
        if (c === 13 || (c === 10 && !afterCr)) counts.line++;
        if (c === 13 || c === 10) lineStart = at;
        afterCr = c === 13;
        continue;
      }
      afterCr = false;
      if (c === 34) {
        if (want === Want.Key || want === Want.KeyOrEnd) want = Want.Colon;
        else if (want === Want.Value || want === Want.ItemOrEnd) {
          began();
          want = Want.CommaOrEnd;
        } else return fail(expected(want));
        inside = true;
      } else if (c === 123 || c === 91) {
        if (want !== Want.Value && want !== Want.ItemOrEnd) return fail(expected(want));
        if (open.length >= deepest) return fail(`This JSON is nested more than ${deepest} levels deep`);
        const list = c === 91;
        // The outer list is no record of its own.
        if (open.length || !list) began();
        else counts.values++;
        open.push(list);
        if (list) counts.arrays++;
        else counts.objects++;
        counts.depth = Math.max(counts.depth, open.length);
        want = list ? Want.ItemOrEnd : Want.KeyOrEnd;
      } else if (c === 125 || c === 93) {
        const list = c === 93;
        const empty = list ? Want.ItemOrEnd : Want.KeyOrEnd;
        if (!open.length || open[open.length - 1] !== list || (want !== Want.CommaOrEnd && want !== empty))
          return fail(want === Want.Value || want === Want.Key ? 'Trailing comma or missing value' : expected(want));
        open.pop();
        ended();
      } else if (c === 44) {
        if (want !== Want.CommaOrEnd) return fail(expected(want));
        want = open[open.length - 1] ? Want.Value : Want.Key;
      } else if (c === 58) {
        if (want !== Want.Colon) return fail(expected(want));
        want = Want.Value;
      } else return fail(expected(want));
      at++;
    }
    before = text.length - lineStart;
    if (last && (inside || want !== Want.Nothing)) return fail(inside ? 'Unterminated string' : 'Unexpected end of the document');
    return { ...counts };
  };
}
function expected(want: Want) {
  return {
    [Want.Value]: 'Expected a value',
    [Want.ItemOrEnd]: "Expected a value or ']'",
    [Want.KeyOrEnd]: "Expected a double-quoted name or '}'",
    [Want.Key]: 'Expected a double-quoted name',
    [Want.Colon]: "Expected ':' after the name",
    [Want.CommaOrEnd]: 'Expected a comma or a closing bracket',
    [Want.Nothing]: 'Unexpected content after the document',
  }[want];
}
