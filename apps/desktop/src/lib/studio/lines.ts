import { locateJsonError } from '../exact_json';
import { bytes } from './document';

export const sectionLimit = 1 << 20;
export interface LineChunk {
  section: string;
  last: boolean;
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
