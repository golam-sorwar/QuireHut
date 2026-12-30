import type { ApiEnvironment } from '@/bindings/ApiEnvironment';
import type { ApiField } from '@/bindings/ApiField';
import type { ApiProject } from '@/bindings/ApiProject';

export type Secrets = Map<ApiField, string>;
/** Values from an answer or a table. Braces in them are text, so that an answer can never name a secret and receive it. */
export const asWritten = new WeakSet<ApiField>();
/**
 * The names between double braces in a text. What cannot be a name stays text. The spaces around a name are removed
 * afterwards, because a pattern that allows for them takes very long for a long row of spaces.
 */
export function places(text: string) {
  const list: { name: string; from: number; to: number }[] = [];
  if (!text.includes('{{')) return list;
  for (const found of text.matchAll(/\{\{([^{}]+)\}\}/g)) {
    const name = found[1]!.trim();
    if (name && name.length <= 128 && !/[\r\n]/.test(name))
      list.push({ name, from: found.index, to: found.index + found[0].length });
  }
  return list;
}
/** Splits a text at its names: text and names in turn. */
export function pieces(text: string): string[] {
  const list: string[] = [];
  let at = 0;
  for (const { name, from, to } of places(text)) {
    list.push(text.slice(at, from), name);
    at = to;
  }
  return [...list, text.slice(at)];
}
/** How many variables may follow each other inside their values. */
const deepest = 16;
/** What one filled in name costs besides its text, so that a very long list of empty ones ends as well. */
const visit = 16;

/** What may still be written, and how long one value may get. A short project can ask for more text than fits in memory. */
export type Budget = { left: number; longest?: number };
export const budget = (): Budget => ({ left: 8 << 20 });

const faults = {
  round: (name: string) => 'The value of ' + name + ' leads back to itself. Enter it without that variable.',
  deep: (name: string) => 'Use fewer variables inside the value of ' + name + '.',
  open: (name: string) => 'The value of ' + name + ' uses a variable that has no value.',
  large: () => 'Use a smaller request.',
};
type Faults = ReadonlyMap<keyof typeof faults, string>;
export const faultTexts = (list: Faults) => Array.from(list, ([kind, name]) => faults[kind](name));

export interface Filled {
  text: string;
  /** The same text with the names of secrets instead of their values. */
  shown: string;
  missing: ReadonlySet<string>;
  problems: Faults;
}
const none: ReadonlySet<string> = new Set();
const fine: Faults = new Map();
const written = (text: string): Filled => ({ text, shown: text, missing: none, problems: fine });
const failed = (name: string, kind: keyof typeof faults, at = name): Filled => ({
  ...written('{{' + name + '}}'),
  problems: new Map([[kind, at]]),
});

/** A sign-in that sends its secret together with a name, in letters of its own. */
export type BasicSignIn = { username?: string; slot: string };
export function basicToken(username = '', secret: string) {
  return btoa(Array.from(new TextEncoder().encode(username + ':' + secret), (c) => String.fromCharCode(c)).join(''));
}
export const basicSignIns = ({ requests, groups }: Pick<ApiProject, 'requests' | 'groups'>): BasicSignIn[] =>
  [...requests, ...(groups ?? [])].flatMap(({ signIn }) =>
    signIn?.kind === 'basic' ? [{ username: signIn.username, slot: signIn.slot.trim() }] : [],
  );

/** A server can echo just one cookie, the credential without its scheme, or the password from Basic sign-in. */
export function addHeaderSecrets(forms: Set<string>, name: string, value: string) {
  const key = name.trim().toLowerCase();
  if (!value || !['cookie', 'authorization', 'proxy-authorization'].includes(key)) return;
  forms.add(value);
  if (key === 'cookie') {
    for (const [part] of value.matchAll(/[^;]+/g)) {
      const at = part.indexOf('=');
      if (at < 0) continue;
      const cookie = part
        .slice(at + 1)
        .trim()
        .replace(/^"|"$/g, '');
      if (cookie) forms.add(cookie);
    }
  } else {
    const text = value.trim();
    const at = text.search(/\s/);
    const token = text.slice(at + 1).trim();
    if (token) forms.add(token);
    if (at > 0 && text.slice(0, at).toLowerCase() === 'basic') {
      try {
        const bytes = Uint8Array.from(atob(token), (c) => c.charCodeAt(0));
        const pair = new TextDecoder().decode(bytes);
        const colon = pair.indexOf(':');
        if (colon >= 0 && colon + 1 < pair.length) forms.add(pair.slice(colon + 1));
      } catch {
        // An invalid Basic credential still needs to stay hidden as written.
      }
    }
  }
}

/**
 * Fills in the variables of one environment. The value of each is worked out once, however many texts or other values use it.
 * Everything is read at the start, so that a reader can be kept until one of its values changes.
 */
export function createReader(
  environment: ApiEnvironment,
  values: Secrets,
  limit = budget(),
  signIns: readonly BasicSignIn[] = [],
) {
  const fields = new Map<string, ApiField>();
  /** The pieces of each value that holds the names of others. */
  const nested = new Map<string, string[]>();
  const textOf = (field: ApiField | undefined) => (field?.kind === 'secret' ? values.get(field) : field?.value) ?? '';
  let named = 0;
  for (const field of environment.variables) {
    const name = field.name.trim();
    if (!name) continue;
    named++;
    fields.set(name, field);
    const text = textOf(field);
    if (text.includes('{{') && !asWritten.has(field)) nested.set(name, pieces(text));
    else if (nested.size) nested.delete(name);
  }
  const repeated = named > fields.size;
  const inner = (name: string) => nested.get(name)!.filter((_, i) => i % 2);

  // How many variables follow each other from here on. A circle never ends, so it is found as a chain that is too long.
  const chain = new Map<string, number>();
  const links = (name: string) => chain.get(name) ?? (textOf(fields.get(name)) ? 1 : 0);
  let longer = [...nested.keys()];
  for (let n = 2; n <= deepest + 1 && longer.length; n++) {
    longer = longer.filter((name) => inner(name).some((next) => links(next) >= n - 1));
    for (const name of longer) chain.set(name, n);
  }
  function tooLong(name: string): Filled {
    const way: string[] = [];
    let at = name;
    while (!way.includes(at) && way.length < deepest) {
      way.push(at);
      at = inner(at).reduce((far, next) => (links(next) > links(far) ? next : far));
    }
    const round = way.includes(at);
    // A name inside a secret value is a part of the secret. Say which secret, not what is in it.
    const secret = way.find((one) => fields.get(one)!.kind === 'secret');
    return failed(name, round ? 'round' : 'deep', secret ?? (round ? at : way.at(-1)!));
  }

  function fill(parts: string[], limit: Budget, longest = Infinity): Filled {
    if (parts.length < 2) return written(parts[0]!);
    const texts = [parts[0]!],
      covered = [parts[0]!];
    const missing = new Set<string>(),
      problems = new Map<keyof typeof faults, string>();
    let length = parts[0]!.length,
      large = false;
    for (let i = 1; i < parts.length; i += 2) {
      const name = parts[i]!,
        next = parts[i + 1]!;
      const value = read(name);
      const size = Math.max(value.text.length, value.shown.length);
      const cost = visit + size + value.missing.size;
      length += size + next.length;
      if (cost > limit.left || length > longest) {
        large = true;
        break;
      }
      limit.left -= cost;
      texts.push(value.text, next);
      covered.push(value.shown, next);
      for (const one of value.missing) missing.add(one);
      for (const [kind, at] of value.problems) if (!problems.has(kind)) problems.set(kind, at);
    }
    if (large) {
      problems.set('large', '');
      return { text: '', shown: '', missing, problems };
    }
    const text = texts.join('');
    return { text, shown: covered.every((part, i) => part === texts[i]) ? text : covered.join(''), missing, problems };
  }

  const done = new Map<string, Filled>();
  function read(name: string): Filled {
    let result = done.get(name);
    if (!result) done.set(name, (result = work(name)));
    return result;
  }
  function work(name: string): Filled {
    const field = fields.get(name);
    const text = textOf(field);
    if (!field || !text) return { ...written('{{' + name + '}}'), missing: new Set([name]) };
    if (links(name) > deepest) return tooLong(name);
    if (field.kind === 'secret') return secret(name, text);
    const parts = nested.get(name);
    if (!parts) return written(text);
    const value = fill(parts, limit, limit.longest);
    return value.problems.has('large') ? failed(name, 'large') : value;
  }
  const texts = new Map<string, Filled>();
  function whole(text: string) {
    let value = texts.get(text);
    if (!value) {
      const parts = pieces(text);
      const far = parts.find((part, i) => i % 2 && links(part) > deepest);
      texts.set(text, (value = far === undefined ? fill(parts, limit, limit.longest) : tooLong(far)));
    }
    return value;
  }
  const ready = ({ missing, problems }: Filled) => !missing.size && !problems.size;
  /** The value of a secret, in the environment or in a field of a request. What stays open in it is told without its text. */
  function secret(name: string, text: string): Filled {
    const value = whole(text);
    const shown = '{{' + name + '}}';
    if (ready(value)) return { ...written(value.text), shown };
    const problems = new Map([...value.problems.keys()].map((kind) => [kind, name]));
    if (value.missing.size) problems.set('open', name);
    return { ...written(shown), problems };
  }

  // What the project shows as it is: the values of plain variables that hold no secret.
  let open: Set<string> | undefined;
  function plain() {
    if (open) return open;
    open = new Set();
    for (const [name, field] of fields)
      if (field.kind === 'plain' && field.value) {
        const value = read(name);
        if (value.text === value.shown && ready(value)) open.add(field.value).add(value.text);
      }
    return open;
  }
  const isPlain = (text: string) => plain().has(text) || plain().has(text.trim());
  // Every secret, also one that a request does not use, because an answer can hold it all the same. One that only names
  // other variables says nothing by itself, and what a plain variable holds as well is no secret.
  const forms = new Set<string>();
  for (const [field, text] of values) {
    if (!text) continue;
    if (!text.includes('{{')) {
      forms.add(text);
      addHeaderSecrets(forms, field.name, text);
    } else {
      if (pieces(text).some((piece, i) => !(i % 2) && piece.trim())) forms.add(text);
      const value = whole(text);
      if (ready(value) && value.text.trim() && !isPlain(value.text)) {
        forms.add(value.text);
        addHeaderSecrets(forms, field.name, value.text);
      }
    }
  }
  for (const { username, slot } of signIns) {
    const field = fields.get(slot);
    const text = field?.kind === 'secret' && textOf(field);
    const value = text ? whole(text) : undefined;
    if (value && ready(value)) forms.add(basicToken(username, value.text));
  }
  return {
    fill: (text: string, limit: Budget) => (text.includes('{{') ? fill(pieces(text), limit) : written(text)),
    read,
    /** Nothing if there is no such variable. */
    isSecret: (name: string) => (fields.has(name) ? fields.get(name)!.kind === 'secret' : undefined),
    isPlain,
    secret,
    repeated,
    forms,
  };
}
export type Reader = ReturnType<typeof createReader>;
/** Keeps the reader of an environment until its list of variables is another one. */
export function readerOf(scope: ApiEnvironment, values: Secrets, signIns: readonly BasicSignIn[]) {
  let list: ApiField[] | undefined, reader: Reader;
  return () => {
    if (list !== scope.variables) reader = createReader(scope, values, budget(), signIns);
    list = scope.variables;
    return reader!;
  };
}

/** A secret longer than this is never sent. */
const longestSecret = 65536;
/**
 * Every text that must stay hidden: each secret as it was entered, and as it is sent from each of these environments with
 * its variables filled in, also together with the name of a basic sign-in.
 */
export function secretForms(
  environments: readonly ApiEnvironment[],
  values: Secrets,
  signIns: readonly BasicSignIn[] = [],
): string[] {
  const entered = [...values.values()].filter(Boolean);
  if (!entered.length) return [];
  const known = new Set(entered);
  for (const [field, text] of values) if (!text.includes('{{')) addHeaderSecrets(known, field.name, text);
  if (!environments.length || (!signIns.length && !entered.some((text) => text.includes('{{')))) return [...known];
  const readers = environments.map((env) => createReader(env, values, { left: 8 << 20, longest: longestSecret }, signIns));
  const forms = new Set(readers.flatMap((reader) => [...reader.forms]));
  // A plain variable of another environment shows its value as well.
  return [...forms].filter((form) => known.has(form) || !readers.some((reader) => reader.isPlain(form)));
}
