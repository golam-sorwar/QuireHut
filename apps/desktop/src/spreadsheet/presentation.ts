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
export function numeric(s: string) {
  return /^[+-]?(?:0|[1-9]\d*)(?:\.\d+)?(?:[Ee][+-]?\d+)?%?$/.test(s);
}
export function fit(rows: string[][]) {
  return (rows[0] ?? []).map((_, c) => {
    let w = 60;
    for (const [r, row] of rows.entries()) {
      let text = 0;
      for (const ch of (row[c] ?? '').slice(0, 64)) text += ch.charCodeAt(0) > 255 ? 14 : 8;
      w = Math.max(w, text + (r === 0 ? 40 : 18));
    }
    return Math.min(w, 280);
  });
}
