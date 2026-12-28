/*
 * The ways in which programs write one and the same text: inside JSON, in an address or a form, and in a web page. A
 * secret is found in each of them, also in one inside another. crates/core/src/secrets.rs does the same for answers and
 * the command line, and both are held to tests/fixtures/secret-spellings.json.
 */

/** Shorter secrets are only found as a whole text. They would stand by chance in every other one. */
const shortest = 4;
/** JSON inside JSON, or an address inside a web page. */
const deepest = 2;

const bytes = '%[c-d][\\da-f]%[89ab][\\da-f]|%e[\\da-f](?:%[89ab][\\da-f]){2}|%f[0-7](?:%[89ab][\\da-f]){3}|%[0-7][\\da-f]';
const letters: Record<string, string> = { b: '\b', f: '\f', n: '\n', r: '\r', t: '\t' };
const entities: Record<string, string> = { amp: '&', lt: '<', gt: '>', quot: '"', apos: "'" };
function percent(found: string) {
  try {
    return decodeURIComponent(found);
  } catch {
    return found;
  }
}
const kinds: { sign: string; pattern: RegExp; read: (...found: string[]) => string }[] = [
  {
    sign: '\\',
    pattern: /\\(?:u([\da-f]{4})|(["\\/bfnrt]))/gi,
    // Only the “u” before a number and small letters mean something here.
    read: (all, code, letter) =>
      all[1] === 'U' || (letter && /[BFNRT]/.test(letter))
        ? all
        : code
          ? String.fromCharCode(parseInt(code, 16))
          : (letters[letter!] ?? letter!),
  },
  { sign: '%', pattern: new RegExp(bytes, 'gi'), read: percent },
  { sign: '+', pattern: new RegExp('\\+|' + bytes, 'gi'), read: (all) => (all === '+' ? ' ' : percent(all)) },
  {
    sign: '&',
    pattern: /&(?:#(\d{1,7})|#x([\da-f]{1,6})|(amp|lt|gt|quot|apos));/gi,
    read: (all, decimal, hex, name) => {
      if (name) return entities[name.toLowerCase()]!;
      const code = decimal ? Number(decimal) : parseInt(hex!, 16);
      return code && code < 0x110000 ? String.fromCodePoint(code) : all;
    },
  },
];

/** A text as it is read, and where each letter of it stands in the text as it is written. */
interface Read {
  text: string;
  place: (at: number) => number;
}
function decode({ text, place }: Read, { sign, pattern, read }: (typeof kinds)[number]): Read | undefined {
  if (!text.includes(sign)) return;
  // Where each stretch starts, in the read text and in the written one. Inside a letter that was read, the place stays.
  const starts: [read: number, written: number, letter: boolean][] = [];
  let out = '',
    from = 0;
  for (const found of text.matchAll(pattern)) {
    const value = read(...(found as unknown as string[]));
    if (value === found[0]) continue;
    if (found.index > from) {
      starts.push([out.length, from, false]);
      out += text.slice(from, found.index);
    }
    starts.push([out.length, found.index, true]);
    out += value;
    from = found.index + found[0].length;
  }
  if (!starts.length) return;
  starts.push([out.length, from, false]);
  out += text.slice(from);
  return {
    text: out,
    place(at) {
      let low = 0,
        high = starts.length - 1;
      while (low < high) {
        const middle = (low + high + 1) >> 1;
        if (starts[middle]![0] <= at) low = middle;
        else high = middle - 1;
      }
      const [start, written, letter] = starts[low]!;
      return place(letter ? written : written + at - start);
    },
  };
}
/** The text and everything it can be read as. */
function* readings(read: Read, forms: readonly string[], depth = 0): Generator<Read> {
  yield read;
  if (depth === deepest) return;
  for (const kind of kinds) {
    // Only a space is ever written as “+”.
    if (kind.sign === '+' && !forms.some((form) => form.includes(' '))) continue;
    const next = decode(read, kind);
    if (next) yield* readings(next, forms, depth + 1);
  }
}
const written = (text: string): Read => ({ text, place: (at) => at });

/** Secrets over several lines are written with either line end. */
const lines = (forms: Iterable<string>) => [
  ...new Set(
    [...forms].flatMap((form) => {
      const plain = form.replace(/\r\n?/g, '\n');
      return plain.includes('\n') ? [form, plain, plain.replaceAll('\n', '\r\n')] : form ? [form] : [];
    }),
  ),
];
const kept = new WeakMap<readonly string[], string[]>();
function prepared(forms: readonly string[]) {
  let list = kept.get(forms);
  if (!list) kept.set(forms, (list = lines(forms)));
  return list;
}

/** Whether a text is one of these secrets, or holds one that is long enough to tell, however it is written. */
export function holdsSecret(text: string, forms: readonly string[]): boolean {
  if (!forms.length) return false;
  const list = prepared(forms);
  for (const read of readings(written(text), list))
    if (list.some((form) => read.text === form || (form.length >= shortest && read.text.includes(form)))) return true;
  return false;
}
/** The same for every text inside a value of any shape. */
export function holdsAny(value: unknown, forms: readonly string[]): boolean {
  if (!forms.length) return false;
  if (typeof value === 'string') return holdsSecret(value, forms);
  return !!value && typeof value === 'object' && Object.values(value).some((inner) => holdsAny(inner, forms));
}
/** The text with a mask in the place of each secret in it. */
export function coverSecrets(text: string, forms: readonly string[], mask: string): string {
  if (!forms.length || !text) return text;
  const list = prepared(forms);
  const found: [from: number, to: number][] = [];
  for (const read of readings(written(text), list))
    for (const form of list) {
      if (read.text === form) return mask;
      if (form.length < shortest) continue;
      for (let at = read.text.indexOf(form); at >= 0; at = read.text.indexOf(form, at + form.length))
        found.push([read.place(at), read.place(at + form.length)]);
    }
  found.sort((a, b) => a[0] - b[0] || b[1] - a[1]);
  let out = '',
    done = 0;
  for (const [from, to] of found) {
    if (from >= done) out += text.slice(done, from) + mask;
    done = Math.max(done, to);
  }
  return out + text.slice(done);
}
