import { shallowReactive } from 'vue';
export const covers = shallowReactive(new Map<string, string[][]>());
export function rememberSample(id: string, rows: string[][]) {
  const privateColumns = rows[0]
    ?.slice(0, 4)
    .map((s) => /password|passphrase|secret|token|key|authorization|cookie|bearer/i.test(s));
  covers.delete(id);
  if (covers.size >= 24) covers.delete(covers.keys().next().value!);
  covers.set(
    id,
    rows.slice(0, 4).map((row, r) => row.slice(0, 4).map((s, c) => (r && privateColumns?.[c] ? '•••' : s.slice(0, 16)))),
  );
}
export const FIT_ROW_LIMIT = 200;
export const MIN_COLUMN_WIDTH = 60;
export const MAX_COLUMN_WIDTH = 280;

export function numeric(s: string) {
  return /^[+-]?(?:0|[1-9]\d*)(?:\.\d+)?(?:[Ee][+-]?\d+)?%?$/.test(s);
}
export function fit(rows: string[][]) {
  const sample = rows.slice(0, FIT_ROW_LIMIT);
  const first = sample[0];
  if (!first) return [];
  return first.map((_, c) => {
    let w = MIN_COLUMN_WIDTH;
    for (const [r, row] of sample.entries()) {
      const raw = row[c] ?? '';
      let text = 0;
      for (const ch of raw.slice(0, 64)) text += ch.charCodeAt(0) > 255 ? 14 : ch >= '0' && ch <= '9' ? 9 : 8;
      // Reserve extra room for system sans-serif rendering of ISO dates so they never clip mid-digit.
      const extra = r === 0 ? 40 : /^\d{4}-\d{2}-\d{2}/.test(raw) ? 36 : 18;
      w = Math.max(w, text + extra);
    }
    return Math.min(w, MAX_COLUMN_WIDTH);
  });
}
