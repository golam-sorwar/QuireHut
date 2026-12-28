import type { ApiEnvironment } from '@/bindings/ApiEnvironment';
import type { ApiField } from '@/bindings/ApiField';

export type Secrets = Map<ApiField, string>;
/** Values from an answer or a table. Braces in them are text, so that an answer can never name a secret and receive it. */
export const asWritten = new WeakSet<ApiField>();
/**
 * Splits a text at the names between double braces: text and names in turn. What cannot be a name stays text. The spaces
 * around a name are removed afterwards, because a pattern that allows for them takes very long for a long row of spaces.
 */
export function pieces(text: string): string[] {
  const list: string[] = [];
  let from = 0;
  for (const found of text.matchAll(/\{\{([^{}]+)\}\}/g)) {
    const name = found[1]!.trim();
    if (!name || name.length > 128 || /[\r\n]/.test(name)) continue;
    list.push(text.slice(from, found.index), name);
    from = found.index + found[0].length;
  }
  return [...list, text.slice(from)];
}
/** How many variables may follow each other inside their values. */
const deepest = 16;
/** What one filled in name costs besides its text, so that a very long list of empty ones ends as well. */
const visit = 16;

/** What may still be written, and how long one value may get. A short project can ask for more text than fits in memory. */
export type Budget = { left: number; longest?: number; over?: boolean };
export const budget = (): Budget => ({ left: 8 << 20 });

const faults = {
  round: (name: string) => 'The value of ' + name + ' leads back to itself. Enter it without that variable.',
  deep: (name: string) => 'Use fewer variables inside the value of ' + name + '.',
  open: (name: string) => 'The value of ' + name + ' uses a variable that has no value.',
  large: () => 'Use a smaller request.',
};
type Faults = Map<keyof typeof faults, string>;
export const faultTexts = (list: Faults) => Array.from(list, ([kind, name]) => faults[kind](name));

export interface Filled {
  text: string;
  /** The same text with the names of secrets instead of their values. */
  shown: string;
  missing: Set<string>;
  problems: Faults;
}
const written = (text: string): Filled => ({ text, shown: text, missing: new Set(), problems: new Map() });
const failed = (name: string, kind: keyof typeof faults, at = name): Filled => ({
  ...written('{{' + name + '}}'),
  problems: new Map([[kind, at]]),
});

/**
 * Fills in the variables of one environment. The value of each is worked out once, however many texts or other values use it.
 * Everything is read at the start, so that a reader can be kept until one of its values changes.
 */
export function createReader(environment: ApiEnvironment, values: Secrets, limit = budget()) {
  const fields = new Map<string, { text: string; secret: boolean; parts: string[]; inner: string[] }>();
  let repeated = false;
  for (const field of environment.variables) {
    const name = field.name.trim();
    if (!name) continue;
    repeated ||= fields.has(name);
    const secret = field.kind === 'secret';
    const text = (secret ? values.get(field) : field.value) ?? '';
    const parts = asWritten.has(field) ? [text] : pieces(text);
    fields.set(name, { text, secret, parts, inner: [...new Set(parts.filter((_, i) => i % 2))] });
  }

  // How many variables follow each other from here on. A circle never ends, so it is found as a chain that is too long.
  const chain = new Map<string, number>();
  for (const [name, { text }] of fields) if (text) chain.set(name, 1);
  const links = (name: string) => chain.get(name) ?? 0;
  let longer = [...chain.keys()];
  for (let n = 2; n <= deepest + 1 && longer.length; n++) {
    longer = longer.filter((name) => fields.get(name)!.inner.some((next) => links(next) >= n - 1));
    for (const name of longer) chain.set(name, n);
  }
  function tooLong(name: string): Filled {
    const way: string[] = [];
    let at = name;
    while (!way.includes(at) && way.length < deepest) {
      way.push(at);
      const { inner } = fields.get(at)!;
      at = inner.reduce((far, next) => (links(next) > links(far) ? next : far), inner[0]!);
    }
    const round = way.includes(at);
    // A name inside a secret value is a part of the secret. Say which secret, not what is in it.
    const secret = way.find((one) => fields.get(one)!.secret);
    return failed(name, round ? 'round' : 'deep', secret ?? (round ? at : way.at(-1)!));
  }

  function fill(parts: string[], limit: Budget, longest = Infinity): Filled {
    if (parts.length < 2) return written(parts[0]!);
    const texts = [parts[0]!],
      covered = [parts[0]!];
    const missing = new Set<string>(),
      problems: Faults = new Map();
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
        limit.over ||= cost > limit.left;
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
    if (!field?.text) return { ...written('{{' + name + '}}'), missing: new Set([name]) };
    if (links(name) > deepest) return tooLong(name);
    if (field.secret) return secret(name, field.text);
    const value = fill(field.parts, limit, limit.longest);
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
    const problems: Faults = new Map([...value.problems.keys()].map((kind) => [kind, name]));
    if (value.missing.size) problems.set('open', name);
    return { ...written(shown), problems };
  }

  // Every secret, also one that a request does not use, because an answer can hold it all the same.
  const forms = new Set<string>();
  for (const text of values.values()) {
    if (!text) continue;
    forms.add(text);
    if (text.includes('{{') && ready(whole(text))) forms.add(whole(text).text);
  }
  return {
    fill: (text: string, limit: Budget) => fill(pieces(text), limit),
    read,
    isSecret: (name: string) => fields.get(name)?.secret,
    secret,
    repeated,
    forms,
  };
}
export type Reader = ReturnType<typeof createReader>;

/** A secret longer than this is never sent. */
const longestSecret = 65536;
/**
 * Every text that must stay hidden: each secret as it was entered, and as it is sent from each of these environments with
 * its variables filled in.
 */
export function secretForms(environments: readonly ApiEnvironment[], values: Secrets): string[] {
  const forms = new Set([...values.values()].filter(Boolean));
  if ([...forms].some((text) => text.includes('{{')))
    for (const environment of environments)
      for (const form of createReader(environment, values, { left: 8 << 20, longest: longestSecret }).forms) forms.add(form);
  return [...forms];
}
/** Whether a text is one of these, or holds one that is long enough to tell. */
export const holdsSecret = (text: string, forms: readonly string[]) =>
  forms.some((form) => text === form || (form.length >= 4 && text.includes(form)));
/** The same for every text inside a value of any shape. */
export function holdsAny(value: unknown, forms: readonly string[]): boolean {
  if (!forms.length) return false;
  if (typeof value === 'string') return holdsSecret(value, forms);
  return !!value && typeof value === 'object' && Object.values(value).some((inner) => holdsAny(inner, forms));
}
