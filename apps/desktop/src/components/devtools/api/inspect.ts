import type { ApiField } from '@/bindings/ApiField';
import type { ApiProject } from '@/bindings/ApiProject';
import type { ApiRequest } from '@/bindings/ApiRequest';
import { readJson, type JsonNode } from '@/lib/exact_json';
import {
  addressCredential,
  assigned,
  auth,
  filterQuery,
  jsonCredential,
  literal,
  params,
  pasted,
  pastedField,
  queryCredential,
  sensitive,
  template,
} from './credentials';
import { createReader, pieces, places, type Budget, type Secrets } from './variables';

/*
 * Looks for passwords that only show when the variables of an environment are filled in. A text and all it holds is read
 * once. After that only the places that hold a name are read again, and each of them once for every different value. So
 * many environments, many equal requests and long values cost little, and nothing is left out.
 */

/** How a filled in place is read. */
type Kind = 'address' | 'field' | 'name' | 'pair' | 'text' | 'window' | 'quoted' | 'start' | 'string' | 'password' | 'json';
interface Spec {
  kind: Kind;
  /** One text, or the name and the value of a field. */
  texts: readonly string[];
}
/** What is known about a text before any name in it is filled in. */
interface Look {
  /** It holds a password as it is written. */
  written: boolean;
  parts: Spec[];
  /** Read instead of `parts` where the filled in text is no JSON after all. */
  otherwise?: () => Spec[];
  /** Holds a password beside the names, which counts where the filled in text is JSON. */
  fixed?: boolean;
}

/** How much of a longer text around a name decides what the name stands for. */
const near = 100;
const separator = /[\s{[,;&?]/;
/** Marks for names in a text that is taken apart. A text that already holds one is read in another way. */
const mark = /[\uE000-\uE002]/;
const uses = (text = '') => text.includes('{{') && places(text).length > 0;

/**
 * The surroundings of each name, from one separator to another. A line that neither gives a value to the next one nor takes
 * one from it is read by itself, so that equal lines are read once.
 */
function windows(text: string, kind: 'window' | 'quoted' = 'window'): Spec[] {
  const list: string[] = [];
  let first = 0,
    last = 0;
  const add = () => {
    let from = first;
    // A name between quotation marks can go on in the next line.
    let quoted = false;
    for (const { 0: found, index } of text.slice(first, last).matchAll(/\\[^]|"|(?<=[^\s:=}])[^\S\n]*\n\s*(?=[^\s:={])/g)) {
      if (found === '"') quoted = !quoted;
      else if (!quoted && found[0] !== '\\') {
        list.push(text.slice(from, first + index));
        from = first + index + found.length;
      }
    }
    list.push(text.slice(from, last));
  };
  for (const { from, to } of places(text)) {
    let start = from;
    while (start > last && /\s/.test(text[start - 1]!)) start--;
    start = Math.max(last, start - near);
    while (start > last && !separator.test(text[start - 1]!)) start--;
    if (start > last) {
      add();
      first = start;
    }
    last = Math.max(last, Math.min(text.length, to + near));
    while (last < text.length && !separator.test(text[last]!)) last++;
  }
  add();
  return [...new Set(list)].filter(uses).map((part) => ({ kind, texts: [part] }));
}
/** The start of a text decides whether it is a scheme with a token, such as `Bearer …`. */
function beginning(text: string): Spec[] {
  let start = '';
  const list = pieces(text);
  // The first word is written already, and it is another one.
  if (/^\s*\S+\s/.test(list[0]!) && !auth.test(list[0]!.trim() + ' x')) return [];
  for (let i = 0; i < list.length && start.length < 2 * near; i++)
    start += i % 2 ? '{{' + list[i] + '}}' : list[i]!.length > near ? list[i]!.slice(0, near) + '…' : list[i];
  return uses(start) ? [{ kind: 'start', texts: [start] }] : [];
}
function textParts(text: string): Spec[] {
  // What a name at the start stands for decides how all the rest is read.
  if (places(text)[0]?.from === text.length - text.trimStart().length) return [{ kind: 'text', texts: [text] }];
  // In a text that is almost JSON, a token can stand between quotation marks.
  return [...beginning(text), ...windows(text, /^\s*[{[]/.test(text) ? 'quoted' : 'window')];
}

const long = (text: string) => (text.length > 2 * near ? text.slice(0, near) + '…' + text.slice(-near) : text);
/** Keep just the edges around the names. No names means there is nothing to fill in. */
function brief(text: string) {
  const found = places(text);
  if (!found.length) return;
  let result = '',
    from = 0;
  for (const place of found) {
    result += long(text.slice(from, place.from)) + '{{' + place.name + '}}';
    from = place.to;
  }
  return result + long(text.slice(from));
}

function jsonLook(raw: string): Look | undefined {
  if (mark.test(raw)) return;
  const found = places(raw);
  if (found[0]?.from === 0) return;
  // A name outside quotation marks stands for a whole value. Keep the original text until one needs replacing.
  let marked = '',
    from = 0,
    copied = 0,
    quoted = false;
  const quotes = /\\[^]|"/g;
  for (const [i, place] of found.entries()) {
    const text = raw.slice(from, place.from);
    let token;
    while ((token = quotes.exec(text))) if (token[0] === '"') quoted = !quoted;
    if (!quoted) {
      marked += raw.slice(copied, place.from) + '"\uE000' + i + '"';
      copied = place.to;
    }
    from = place.to;
  }
  const bare = copied !== 0;
  const doc = readJson(bare ? marked + raw.slice(copied) : raw);
  if (!doc.ok) return;
  const parts: Spec[] = [];
  let fixed = false;
  function walk(node: JsonNode, hidden: boolean, before: string, after: string) {
    if (node.kind === 'object') {
      for (const [name, child] of node.entries) {
        const key = brief(name);
        if (key === undefined) {
          walk(child, hidden || sensitive(name), before, after);
          continue;
        }
        const start = before + '{' + JSON.stringify(key) + ':';
        const value = !hidden && jsonCredential(child, true) ? '1' : 'null';
        parts.push({ kind: 'json', texts: [start + value + '}' + after] });
        walk(child, hidden, start, '}' + after);
      }
    } else if (node.kind === 'array') for (const item of node.items) walk(item, hidden, before, after);
    else {
      const name = node.kind === 'string' && node.value[0] === '\uE000' ? found[Number(node.value.slice(1))]!.name : undefined;
      const text = name !== undefined ? '{{' + name + '}}' : node.kind === 'string' ? brief(node.value) : undefined;
      if (text === undefined) {
        fixed ||= jsonCredential(node, hidden);
        return;
      }
      if (name === undefined && !before) parts.push({ kind: hidden ? 'password' : 'string', texts: [text] });
      else {
        const value = (hidden ? '{"password":' : '{"value":') + (name === undefined ? JSON.stringify(text) : text) + '}';
        parts.push({ kind: 'json', texts: [before + value + after] });
      }
    }
  }
  walk(doc.root, false, '', '');
  let instead: Spec[] | undefined;
  return {
    written: bare ? assigned(raw) : jsonCredential(doc.root),
    parts,
    fixed: bare && fixed,
    otherwise: () => (instead ??= windows(raw, 'quoted')),
  };
}
function look(text: string): Look {
  const raw = text.trim();
  if (/^[{[]/.test(raw)) {
    const json = jsonLook(raw);
    if (json) return json;
  }
  if (!uses(raw)) return { written: pasted(raw), parts: [] };
  return { written: !template.test(raw) && (auth.test(raw) || assigned(raw)), parts: textParts(raw) };
}
function formLook(text: string): Look {
  const parts: Spec[] = [];
  if (uses(text)) {
    let from = 0;
    const named = places(text);
    let next = 0;
    while (from <= text.length) {
      // An “&” inside a name does not end the pair.
      let to = text.indexOf('&', from);
      while (to >= 0 && next < named.length && named[next]!.to <= to) next++;
      if (to >= 0 && next < named.length && named[next]!.from < to) to = text.indexOf('&', named[next]!.to);
      if (to < 0) to = text.length;
      const pair = brief(text.slice(from, to));
      if (pair !== undefined) parts.push({ kind: 'pair', texts: [pair] });
      from = to + 1;
    }
  }
  return { written: params(text), parts };
}
/** An address in which only what stands beside a name is kept, so that most requests to one server look the same. */
function addressParts(text: string): Spec[] {
  if (!uses(text)) return [];
  if (mark.test(text)) return [{ kind: 'address', texts: [text] }];
  const names: string[] = [];
  let plain = '';
  for (const [i, piece] of pieces(text).entries()) plain += i % 2 ? '\uE000' + (names.push(piece) - 1) + '\uE001' : piece;
  const end = plain.search(/[?#]/);
  const segments = (end < 0 ? plain : plain.slice(0, end)).split('/');
  const kept: string[] = [];
  let next = '';
  // From the end, because a segment such as “token” makes the one after it a password. Empty ones count for nothing.
  for (const segment of segments.reverse()) {
    if (!segment) kept.push('');
    else {
      if (segment.includes('\uE000')) kept.push(segment);
      // A parameter such as “:id” is no password, whatever stands before it.
      else if (!addressCredential('token/' + segment)) kept.push(':x');
      else if (next.includes('\uE000')) kept.push(addressCredential(segment + '/x') ? 'token' : 'x');
      else if (kept.at(-1) !== 'x') kept.push('x');
      next = segment;
    }
  }
  kept.reverse();
  const pairs = end < 0 ? [] : plain.slice(end + 1).split(/[?#&]/);
  const query = pairs.filter((pair) => pair.includes('\uE000')).join('&');
  const reduced = kept.join('/') + (end < 0 ? '' : '?' + query);
  return [{ kind: 'address', texts: [reduced.replace(/\uE000(\d+)\uE001/g, (_, i: string) => '{{' + names[Number(i)] + '}}')] }];
}
function fieldParts(field: ApiField): Spec[] {
  if (field.kind === 'secret') return uses(field.name) ? [{ kind: 'name', texts: [field.name] }] : [];
  if (!uses(field.name) && !uses(field.value)) return [];
  const start =
    places(field.value)[0]?.from === 0 ? field.value : (beginning(field.value)[0]?.texts[0] ?? field.value.slice(0, near));
  return [{ kind: 'field', texts: [field.name, start] }];
}

/** One look at each different text. Those of the last check are kept, because most of a project stays as it is. */
let earlier = new Map<string, Look>();

interface Value {
  id: number;
  text: string;
  /** Its start and its end. The middle of a long one is read once by itself. */
  edges: string;
  /** The same for every kind of reading, because a long middle holds nothing but ordinary letters. */
  brief: string;
  path: string;
  /** The edges of what it stands for between quotation marks, unless it ends such a text. */
  quoted?: string;
}
function unquoted(text: string) {
  if (!/["\\\0-\x1f]/.test(text)) return long(text);
  try {
    return long(JSON.parse('"' + text + '"') as string);
  } catch {
    return undefined;
  }
}
interface Part extends Spec {
  pieces: string[][];
  verdicts: Map<string, Verdict>;
  /** The environments in which this place is no JSON, once it was read in all of them. */
  broken?: number[];
}
type Verdict = 'fine' | 'secret' | 'broken';
/** There is no time left. */
class Late extends Error {}
/** A value that is longer than any that is read. */
class TooLong extends Error {}

export type Finding = { request: number; part?: string; unread?: boolean };
/** The first request that holds a password, as it is written or with the values of an environment. */
export function findCredential(project: ApiProject): Finding | undefined {
  // A small file can ask for more text than there is time for. What stands beside these limits is not passed as if it were read.
  let effort = 16 << 20;
  const limit: Budget = { left: 64 << 20, longest: 4 << 20 };
  function spend(n: number) {
    effort -= n;
    if (effort < 0) throw new Late();
  }
  let skipped = false;
  const none: Secrets = new Map();
  const readers = project.environments
    .filter((env) => env.variables.some((field) => field.kind === 'plain'))
    .map((env) => ({ reader: createReader(env, none, limit), values: new Map<string, Value>() }));
  const values = new Map<string, Value>();
  function value(env: (typeof readers)[number], name: string) {
    let found = env.values.get(name);
    if (found) return found;
    const { shown: text, problems } = env.reader.read(name);
    if (problems.has('large')) throw new TooLong();
    found = values.get(text);
    if (!found) {
      const middle = text.length > 2 * near ? text.slice(near, -near) : '"';
      const ordinary = !/["'\\{}[\]:=&?#\0-\x1f]/.test(middle);
      found = {
        id: values.size,
        text,
        edges: long(text),
        brief: ordinary ? long(text) : text,
        path: ordinary && !/[/%]/.test(middle) ? long(text) : text,
        quoted: unquoted(text),
      };
      values.set(text, found);
    }
    env.values.set(name, found);
    return found;
  }

  const inside = new Map<number, boolean>();
  /** Whether a long value gives a value to such a name by itself, wherever it stands. */
  function assigns(list: string[], env: (typeof readers)[number]) {
    return list.some((name, i) => {
      if (!(i % 2)) return false;
      const { id, text, brief } = value(env, name);
      if (brief.length <= 2 * near + 1) return false;
      let found = inside.get(id);
      if (found === undefined) {
        spend(text.length);
        inside.set(id, (found = assigned(text)));
      }
      return found;
    });
  }
  function judge({ kind, pieces }: Part, env: (typeof readers)[number]): Verdict {
    /** `weight` is how much longer this way of reading takes than looking for assignments. */
    const fill = (list: string[], use: 'edges' | 'brief' | 'path', weight = 1) => {
      const text = list.map((piece, i) => (i % 2 ? value(env, piece)[use] : piece)).join('');
      spend(text.length * weight);
      return text;
    };
    const [first, second] = pieces;
    const secret = (is: boolean): Verdict => (is ? 'secret' : 'fine');
    const json = (text: string): Verdict => {
      const doc = readJson(text);
      return doc.ok ? secret(jsonCredential(doc.root)) : 'broken';
    };
    switch (kind) {
      case 'address': {
        const address = fill(first!, 'path', 8);
        return secret(addressCredential(address, filterQuery({ address, query: [] })));
      }
      case 'field': {
        const name = fill(first!, 'brief').trim();
        return secret(pasted(name) || literal(name, fill(second!, 'edges')));
      }
      case 'name':
        return secret(pasted(fill(first!, 'brief')));
      case 'pair':
        return secret(params(fill(first!, 'brief', 8)));
      case 'text': {
        const text = fill(first!, 'edges');
        if (/^\s*[{[]/.test(text)) return secret(pasted(fill(first!, 'brief', 2)));
        return secret(pasted(text) || assigns(first!, env));
      }
      case 'start':
        return secret(literal('', fill(first!, 'edges')));
      case 'window':
      case 'quoted': {
        const text = fill(first!, 'edges');
        const quoted = () => [...text.matchAll(/"((?:[^"\\]|\\.)*)"/g)].some((m) => literal('', m[1]!));
        return secret(assigned(text) || (kind === 'quoted' && quoted()) || assigns(first!, env));
      }
      case 'string':
      case 'password': {
        const name = kind === 'password' ? 'password' : '';
        const text = first!.map((piece, i) => (i % 2 ? value(env, piece).quoted : piece));
        if (!text.includes(undefined)) return secret(literal(name, text.join('')));
        const list = first!.map((piece, i) => (i % 2 ? piece : JSON.stringify(piece).slice(1, -1)));
        return json('{"' + (name || 'value') + '":"' + fill(list, 'brief', 2) + '"}');
      }
      case 'json':
        return json(fill(first!, 'brief', 2));
    }
  }
  function read(part: Part, env: (typeof readers)[number]) {
    spend(8);
    let key = '';
    try {
      for (const list of part.pieces) for (let i = 1; i < list.length; i += 2) key += value(env, list[i]!).id + ',';
    } catch (e) {
      if (!(e instanceof TooLong)) throw e;
      skipped = true;
      return 'fine';
    }
    let verdict = part.verdicts.get(key);
    if (!verdict) {
      spend(near);
      part.verdicts.set(key, (verdict = judge(part, env)));
    }
    return verdict;
  }

  const parts = new Map<string, Part>();
  function known(spec: Spec) {
    const key = spec.kind + '\0' + spec.texts.join('\0');
    let part = parts.get(key);
    if (!part) parts.set(key, (part = { ...spec, pieces: spec.texts.map(pieces), verdicts: new Map() }));
    return part;
  }
  /** Where a place is no JSON. Nothing if it holds a password. */
  function check(spec: Spec): number[] | undefined {
    const part = known(spec);
    if (part.broken) return part.broken;
    const broken: number[] = [];
    for (const [i, env] of readers.entries()) {
      const verdict = read(part, env);
      if (verdict === 'secret') return;
      if (verdict === 'broken') broken.push(i);
    }
    return (part.broken = broken);
  }
  /** `beside` is read as well where the text is no JSON. */
  function holds({ parts, otherwise, fixed }: Look, beside: () => Spec[] = () => []): boolean {
    const broken = new Set(otherwise ? [] : readers.keys());
    for (const spec of parts) {
      const list = check(spec);
      if (!list) return true;
      for (const env of list) broken.add(env);
    }
    if (fixed && broken.size < readers.length) return true;
    if (!broken.size) return false;
    const list = [...(otherwise?.() ?? []), ...beside()].map(known);
    return [...broken].some((env) => list.some((part) => read(part, readers[env]!) === 'secret'));
  }

  const looks = new Map<string, Look>();
  function seen(text: string, form = false) {
    const key = (form ? '&' : '=') + text;
    let found = looks.get(key) ?? earlier.get(key);
    found ??= form ? formLook(text) : look(text);
    looks.set(key, found);
    return found;
  }
  function written(request: ApiRequest, body: Look) {
    const filters = filterQuery(request);
    if (addressCredential(request.address, filters)) return 'address';
    if (request.query.some((field) => queryCredential(field, filters))) return 'query';
    if (request.headers.some(pastedField)) return 'headers';
    if (request.fields?.some(pastedField) || body.written) return 'body';
    if (request.variables && seen(request.variables).written) return 'GraphQL variables';
    return pasted(request.description ?? '') ? 'notes' : '';
  }
  function filled(request: ApiRequest, body: Look) {
    const { format, signIn: sign } = request;
    const signs = sign && ['bearer', 'basic', 'key'].includes(sign.kind);
    // Sign-in replaces a header of the same name.
    const own = signs ? (sign.kind === 'key' ? sign.header?.trim() || 'X-API-Key' : 'Authorization').toLowerCase() : '';
    const headers = request.headers.filter((f) => !own || f.name.trim().toLowerCase() !== own);
    const fields = format === 'multipart' || format === 'form' ? (request.fields ?? []) : [];
    const list = [...request.query, ...headers, ...fields];
    if ([...addressParts(request.address.trim()), ...list.flatMap(fieldParts)].some((spec) => !check(spec))) return true;
    if (list.some((field) => field.kind === 'plain' && uses(field.value) && holds(seen(field.value)))) return true;
    // The query of GraphQL is sent as one text inside the body.
    if (format === 'graphql') {
      const variables = request.variables?.trim() ?? '';
      if (beginning(request.body).some((spec) => !check(spec)) || holds(seen(variables))) return true;
      return !!variables && holds(seen('{"variables":' + variables + '}'), () => windows(request.body));
    }
    return !(format === 'form' && fields.length) && holds(body);
  }
  // A password further on is the better answer than something that was not read.
  let unread: Finding | undefined;
  try {
    for (const [i, request] of project.requests.entries()) {
      const body = seen(request.body, request.format === 'form');
      const part = written(request, body);
      if (part) return { request: i, part };
      try {
        if (readers.length && filled(request, body)) return { request: i };
      } catch (e) {
        if (!(e instanceof Late)) throw e;
        return unread ?? { request: i, unread: true };
      }
      if (skipped) unread ??= { request: i, unread: true };
    }
  } finally {
    earlier = looks;
  }
  return unread;
}
