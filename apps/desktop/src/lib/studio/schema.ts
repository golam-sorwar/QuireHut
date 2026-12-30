import type { JsonNode } from '../exact_json';
import { parse, type Branch } from './document';

const draft = 'https://json-schema.org/draft/2020-12/schema';
const maxRefs = 32;
export type Schema = Rule | boolean;
type Rule = {
  $ref?: string;
  $defs?: Record<string, Schema>;
  title?: string;
  description?: string;
  type?: string | string[];
  required?: string[];
  properties?: Record<string, Schema>;
  items?: Schema;
  additionalProperties?: Schema;
  enum?: unknown[];
};
export function infer(nodes: JsonNode[]): Rule {
  const kinds = [...new Set(nodes.map((v) => v.kind))];
  const result: Rule = {};
  if (kinds.length) result.type = kinds.length === 1 ? kinds[0] : kinds;
  const objects = nodes.filter((n) => n.kind === 'object');
  const arrays = nodes.filter((n) => n.kind === 'array');
  if (arrays.length) result.items = infer(arrays.flatMap((a) => a.items));
  if (objects.length) {
    const fields = new Map<string, JsonNode[]>();
    for (const obj of objects)
      for (const [k, v] of obj.entries) {
        if (!fields.has(k)) fields.set(k, []);
        fields.get(k)!.push(v);
      }
    result.properties = Object.fromEntries([...fields].map(([key, v]) => [key, infer(v)]));
    result.required = [...fields].filter(([, v]) => v.length === objects.length).map(([k]) => k);
  }
  return result;
}
export function schemaFor(root: JsonNode) {
  return JSON.stringify({ $schema: draft, ...infer([root]) }, null, 2);
}

// API checks share a narrower vocabulary with the command line. Only the editor opts into local references.
export function validateSchema(node: JsonNode, source: string) {
  return validateCompiled(node, compileSchema(source, false)).issues;
}

export function validateStudioSchema(node: JsonNode, source: string, rows: Branch[]) {
  return validateCompiled(node, compileSchema(source), rows);
}

function fail(msg: string): never {
  throw Error('Schema · ' + msg);
}

function property(r: Rule, key: string) {
  return r.properties && Object.hasOwn(r.properties, key) ? r.properties[key] : undefined;
}

// Walk schema-bearing keywords only. A properties or $defs dictionary is not itself a schema.
function resolve(root: Schema, ref: string): Schema {
  if (typeof ref !== 'string' || !ref.startsWith('#')) fail('Only local $ref pointers are supported.');
  let pointer: string;
  try {
    pointer = decodeURIComponent(ref.slice(1));
  } catch {
    return fail('Invalid percent escape in $ref.');
  }
  if (!pointer) return root;
  if (!pointer.startsWith('/') || /~(?![01])/.test(pointer)) fail('Use a local JSON Pointer such as #/$defs/item.');
  const parts = pointer
    .slice(1)
    .split('/')
    .map((s) => s.replaceAll('~1', '/').replaceAll('~0', '~'));
  let current: Schema | undefined = root;
  for (let i = 0; i < parts.length; i++) {
    const key = parts[i]!;
    if (!current || typeof current !== 'object') fail('The $ref does not point to a schema.');
    if (key === 'properties' || key === '$defs') {
      const entries: Record<string, Schema> | undefined = current[key];
      const name = parts[++i];
      if (!entries || name === undefined || !Object.hasOwn(entries, name)) fail('The local $ref target is missing.');
      current = entries[name];
    } else if (key === 'items' || key === 'additionalProperties') current = current[key];
    else fail('The $ref does not point to a schema.');
  }
  return current ?? fail('The local $ref target is missing.');
}

export function compileSchema(source: string, studio = true) {
  if (source.length > 65536) throw Error('Shorten the schema to 65,536 UTF-16 code units or fewer.');
  if (parse(source).repeated.length) throw Error('Use unique keys in the schema.');
  const rule = JSON.parse(studio ? source.replace(/^\uFEFF/, '') : source) as Schema;
  const known = ['$schema', 'title', 'description', 'type', 'properties', 'required', 'items', 'additionalProperties', 'enum'];
  if (studio) known.push('$ref', '$defs');
  const types = ['object', 'array', 'boolean', 'number', 'string', 'null', 'integer'];
  const refs = new Map<Rule, Schema>();
  function check(r: Schema, depth = 0) {
    if (depth > 64) fail('Use schemas up to 64 levels.');
    if (studio && typeof r === 'boolean') return;
    if (!r || typeof r !== 'object' || Array.isArray(r)) fail('Expected an object schema.');
    for (const k of Object.keys(r)) if (!known.includes(k)) fail('Unsupported keyword ' + k.slice(0, 100));
    if ('$schema' in r && r.$schema !== draft) fail('Only the local 2020-12 subset is supported.');
    if (
      studio &&
      ((r.title !== undefined && typeof r.title !== 'string') ||
        (r.description !== undefined && typeof r.description !== 'string'))
    )
      fail('Use text for title and description.');
    if (r.$ref !== undefined) refs.set(r, resolve(rule, r.$ref));
    if (r.type !== undefined) {
      const list = Array.isArray(r.type) ? r.type : [r.type];
      if (!list.length || list.length !== new Set(list).size || !list.every((t) => types.includes(t))) fail('Invalid type.');
    }
    for (const key of ['properties', '$defs'] as const) {
      const children = r[key];
      if (children === undefined) continue;
      if (!children || typeof children !== 'object' || Array.isArray(children)) fail(`Expected ${key} to be an object.`);
      Object.values(children).forEach((item) => check(item, depth + 1));
    }
    if (r.required !== undefined) {
      const keys = r.required;
      if (!Array.isArray(keys) || keys.length !== new Set(keys).size || !keys.every((k) => typeof k === 'string'))
        fail('Invalid required list.');
    }
    if (r.enum !== undefined) {
      if (!Array.isArray(r.enum) || !r.enum.length || r.enum.length > 128) fail('Use a list of 1 to 128 values for enum.');
      for (const v of r.enum) {
        const text = JSON.stringify(v) ?? '';
        if (!text || text.length > 1024) fail('Keep each enum value short enough to show.');
      }
    }
    if (r.additionalProperties !== undefined && typeof r.additionalProperties !== 'boolean') {
      if (!studio) fail('Use true or false for additionalProperties.');
      check(r.additionalProperties, depth + 1);
    }
    if (r.items !== undefined) check(r.items, depth + 1);
  }
  check(rule);
  // Reject cycles without data descent, including in unused definitions. Recursion through a child is bounded below.
  for (const start of refs.keys()) {
    const seen = new Set<Rule>();
    let current: Schema = start;
    while (typeof current === 'object' && refs.has(current)) {
      if (seen.has(current)) fail('A $ref cycle points back to the same value.');
      if (seen.size >= maxRefs) fail('Too many local references in a chain.');
      seen.add(current);
      current = refs.get(current)!;
    }
  }
  return { rule, refs };
}

export function validateCompiled(node: JsonNode, { rule, refs }: ReturnType<typeof compileSchema>, rows?: Branch[]) {
  let budget = 250000;
  const issues: string[] = [];
  const locations: number[] = [];
  const integers = new WeakMap<JsonNode, boolean>();
  function integer(n: JsonNode) {
    if (n.kind !== 'number') return false;
    // Different references can check the same very long number many times.
    if (!integers.has(n)) integers.set(n, isInteger(n.text));
    return integers.get(n);
  }
  const label = (key: string) => (rows && key.length > 100 ? key.slice(0, 100) + '…' : key);
  function spend(count = 1) {
    budget -= count;
    if (budget < 0) fail('Too many checks. Use a smaller schema.');
  }
  function hint(r: Schema | undefined): string {
    if (!r || typeof r === 'boolean') return '';
    if (r.type) return ' (' + [r.type].flat().join(' or ') + ')';
    return hint(refs.get(r));
  }
  function visit(n: JsonNode, r: Schema, path: string, index: number, hops: number) {
    if (issues.length >= 50) return;
    spend();
    const row = rows?.[index];
    const issue = (message: string, at = row?.start) => {
      if (issues.length >= 50) return;
      issues.push(path + ' ' + message);
      if (at !== undefined) locations.push(at);
    };
    if (typeof r === 'boolean') {
      if (!r) issue('is not allowed here.');
      return;
    }
    const target = refs.get(r);
    if (target !== undefined) {
      if (hops >= maxRefs) fail('Too many local references along this path.');
      visit(n, target, path, index, hops + 1);
    }
    if (r.type && ![r.type].flat().some((t) => t === n.kind || (t === 'integer' && integer(n))))
      issue('expects ' + [r.type].flat().join(' or ') + (rows ? '. Found ' + n.kind + '.' : ''));
    if (r.enum) {
      spend(r.enum.length);
      if (!r.enum.some((v) => sameValue(v, n))) issue('must be one of the listed values.');
    }
    let child = index + 1;
    if (n.kind === 'array' && r.items !== undefined) {
      for (const [i, v] of n.items.entries()) {
        if (issues.length >= 50) break;
        visit(v, r.items, path + '[' + i + ']', child, hops);
        if (rows) child = rows[child]!.last + 1;
      }
    }
    if (n.kind === 'object') {
      if (rows) spend(n.entries.length);
      const keys = new Set(n.entries.map(([k]) => k));
      for (const k of r.required ?? []) {
        if (issues.length >= 50) return;
        spend();
        if (!keys.has(k)) issue('needs ' + (rows ? JSON.stringify(label(k)) + hint(property(r, k)) : k), row && row.end - 1);
      }
      for (const [k, v] of n.entries) {
        if (issues.length >= 50) return;
        const next = property(r, k) ?? r.additionalProperties;
        const key = label(k);
        if (next === false) issue('has unexpected key ' + (rows ? JSON.stringify(key) : key), rows?.[child]?.keyStart);
        else if (next && typeof next === 'object') visit(v, next, path + '[' + JSON.stringify(key) + ']', child, hops);
        if (rows) child = rows[child]!.last + 1;
      }
    }
  }
  visit(node, rule, '$', 0, 0);
  return { issues, locations };
}
/** Compares a value from the schema with a document value. Spelling of numbers does not matter. */
function sameValue(expected: unknown, node: JsonNode): boolean {
  switch (node.kind) {
    case 'string':
      return typeof expected === 'string' && expected === node.value;
    case 'number':
      return (
        typeof expected === 'number' &&
        Number.isFinite(expected) === Number.isFinite(Number(node.text)) &&
        expected === Number(node.text)
      );
    case 'boolean':
      return typeof expected === 'boolean' && expected === node.value;
    case 'null':
      return expected === null;
    case 'array':
      return (
        Array.isArray(expected) && expected.length === node.items.length && expected.every((v, i) => sameValue(v, node.items[i]!))
      );
    case 'object':
      return (
        !!expected &&
        typeof expected === 'object' &&
        !Array.isArray(expected) &&
        node.entries.length === Object.keys(expected).length &&
        node.entries.every(([k, v]) => Object.hasOwn(expected, k) && sameValue((expected as Record<string, unknown>)[k], v))
      );
  }
}

/** One choice the schema offers at the caret: a missing object key or a listed value. */
export interface Suggestion {
  label: string;
  text: string;
  from: number;
  to: number;
}

/** Schema-driven choices for the caret: keys of the object around it, or listed values of its string. */
export function schemaSuggestions(source: string, rows: Branch[], at: number, schemaSource: string): Suggestion[] {
  if (!source || !schemaSource.trim() || source.length > 1048576) return [];
  const row = rows.findLast((r) => r.start <= at && at <= r.end);
  if (!row) return [];
  let compiled: ReturnType<typeof compileSchema>;
  try {
    compiled = compileSchema(schemaSource);
  } catch {
    return [];
  }
  // Follow the keys and positions from the root of the document to the row under the caret.
  const trail: Branch[] = [];
  for (let c: Branch | undefined = row; c; c = c.parent >= 0 ? rows[c.parent] : undefined) trail.unshift(c);
  let rule: Schema = compiled.rule;
  for (let i = 0; i + 1 < trail.length; i++) {
    rule = follow(compiled, rule);
    const parent = trail[i]!;
    if (typeof rule !== 'object') return [];
    const child = trail[i + 1]!;
    const next =
      parent.kind === 'object'
        ? (property(rule, child.key) ?? rule.additionalProperties)
        : parent.kind === 'array'
          ? rule.items
          : undefined;
    if (!next) return [];
    rule = next;
  }
  rule = follow(compiled, rule);
  if (typeof rule !== 'object') return [];
  if (row.kind === 'object') {
    if (!rule.properties) return [];
    const present = new Set(rows.filter((r) => r.parent === row.id).map((r) => r.key));
    const out: Suggestion[] = [];
    for (const key of [...(rule.required ?? []), ...Object.keys(rule.properties)]) {
      if (out.length >= 8) break;
      if (!key || key.length > 100 || present.has(key) || out.some((s) => s.label === key)) continue;
      // Inside an existing key name the choice renames that key; elsewhere it adds a new one.
      const token = keyTokenAt(source, at);
      if (token) out.push({ label: key, text: JSON.stringify(key).slice(1, -1), from: token.start + 1, to: token.end - 1 });
      else {
        // A key needs its own comma unless the caret sits where the first one begins.
        const before = source.slice(0, at).trimEnd();
        const last = before.at(-1);
        if (last === ':') return [];
        const lead = !before || last === '{' || last === ',' ? '' : ', ';
        out.push({ label: key, text: lead + JSON.stringify(key) + ': ', from: at, to: at });
      }
    }
    return out;
  }
  if (row.kind === 'string' && Array.isArray(rule.enum)) {
    const current = source.slice(row.start + 1, row.end - 1);
    const out: Suggestion[] = [];
    for (const v of rule.enum) {
      if (out.length >= 8) break;
      if (typeof v !== 'string' || v === current) continue;
      out.push({ label: v, text: JSON.stringify(v).slice(1, -1), from: row.start + 1, to: row.end - 1 });
    }
    return out;
  }
  return [];
}

function follow(compiled: ReturnType<typeof compileSchema>, rule: Schema): Schema {
  while (typeof rule === 'object' && compiled.refs.has(rule)) rule = compiled.refs.get(rule)!;
  return rule;
}

/** A quoted name the caret sits inside or right after, when a colon follows: a key rather than a value. */
function keyTokenAt(source: string, at: number): { start: number; end: number } | undefined {
  for (const match of source.matchAll(/"(?:[^"\\]|\\.)*"/g)) {
    const start = match.index!;
    const end = start + match[0].length;
    if (at > start && at <= end) return /^\s*:/.test(source.slice(end)) ? { start, end } : undefined;
    if (start >= at) break;
  }
  return undefined;
}

/** Says in plain words whether an answer fits a schema, naming the first mismatch only. */
export function schemaVerdict(answer: string, schemaSource: string): string {
  let doc: ReturnType<typeof parse>;
  try {
    doc = parse(answer);
  } catch (e) {
    return 'The answer is not JSON that can be read. ' + (e instanceof Error ? e.message : String(e));
  }
  if (doc.repeated.length) return 'The answer repeats a key, so it cannot be checked against a schema.';
  try {
    const issues = validateSchema(doc.root, schemaSource);
    if (!issues.length) return 'The answer fits the schema.';
    const first = issues[0]!;
    return 'First mismatch — ' + (first.endsWith('.') ? first : first + '.');
  } catch (e) {
    return 'Check the schema first. ' + (e instanceof Error ? e.message : String(e));
  }
}

function isInteger(raw: string) {
  const [mantissa, exp] = raw.split(/[eE]/);
  const digits = mantissa!.replace(/[-.]/g, '');
  const fraction = mantissa!.split('.')[1]?.length ?? 0;
  let end = digits.length;
  while (end && digits[end - 1] === '0') end--;
  return !end || Number(exp ?? 0) >= fraction - (digits.length - end);
}
