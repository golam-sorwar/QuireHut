import { sampleAddress } from '../devtools/sampleData';
import type { JsonNode } from '../exact_json';
import { indexDocument, limit, parse, type Options } from './document';
import { compileSchema, infer, validateCompiled, type Schema } from './schema';

// Never use example values, annotations, the clock or a system source of randomness.
export function samples(source: string, root: JsonNode, { sampleTemplate, sampleCount, seed }: Options) {
  if (!Number.isInteger(sampleCount) || sampleCount < 1 || sampleCount > 1000) throw Error('Choose 1 to 1,000 samples.');
  if (!Number.isInteger(seed) || seed < 0 || seed > 0xffffffff) throw Error('Choose a whole seed from 0 to 4,294,967,295.');
  const { rule, refs } = compileSchema(sampleTemplate ? JSON.stringify(infer([root])) : source);
  function random(range: number) {
    seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
    return Math.floor((seed / 4294967296) * range);
  }
  function text(key: string) {
    const n = random(1000000);
    if (/e[-_ ]?mail|recipient/i.test(key)) return sampleAddress(n);
    if (/date|createdAt|updatedAt/i.test(key)) return new Date(Date.UTC(2025, 0, 1 + random(730))).toISOString().slice(0, 10);
    if (/name$/i.test(key)) {
      const first = ['Ari', 'Mira', 'Sol', 'Kai', 'Ivy', 'Nova'][random(6)];
      const last = ['Lake', 'Chen', 'Stone', 'Roy', 'Vale', 'Reed'][random(6)];
      return /first/i.test(key) ? first : /last/i.test(key) ? last : `${first} ${last}`;
    }
    if (/city/i.test(key)) return ['Tokyo', 'Lima', 'Dhaka', 'Oslo', 'Dakar'][random(5)];
    if (/phone/i.test(key)) return '+1 202 555 01' + String(random(100)).padStart(2, '0');
    return `Sample ${n + 1}`;
  }

  // Collect sibling constraints without rewriting the reference graph. Check the finished list against it below.
  let checks = 100000,
    remaining = limit;
  function shape(start: Schema) {
    const rules = [];
    let current: Schema | undefined = start;
    while (typeof current === 'object') {
      if (--checks < 0) throw Error('Too many sample checks. Choose a smaller count or schema.');
      rules.push(current);
      current = refs.get(current);
    }
    if (current === false) throw Error('A false schema cannot produce a sample here.');
    const type = rules.find((r) => r.type)?.type;
    const kind = Array.isArray(type) ? (type.find((t) => t !== 'null') ?? 'null') : type;
    if (kind) return { kind, rules };
    if (rules.some((r) => r.properties || r.required)) return { kind: 'object', rules };
    return { kind: rules.some((r) => r.items !== undefined) ? 'array' : 'string', rules };
  }
  let values = 0;
  function make(schema: Schema, key: string, depth: number): unknown {
    if (depth > 16) throw Error('Use a non-recursive sample shape up to 16 levels deep.');
    if (++values > 25000) throw Error('Reduce the count or fields to generate up to 25,000 values.');
    const { kind, rules } = shape(schema);
    switch (kind) {
      case 'object': {
        const fields = new Map<string, Schema>();
        for (const r of rules) {
          const entries = Object.entries(r.properties ?? {});
          checks -= entries.length + (r.required?.length ?? 0);
          if (checks < 0) throw Error('Too many sample checks. Choose a smaller count or schema.');
          for (const [name, child] of entries) if (!fields.has(name) || fields.get(name) === true) fields.set(name, child);
          for (const name of r.required ?? []) if (!fields.has(name)) fields.set(name, r.additionalProperties ?? true);
        }
        const object = Object.create(null) as Record<string, unknown>;
        for (const [name, child] of fields) {
          if (child === false) continue;
          remaining -= name.length + 3;
          if (remaining < 0) throw Error('Reduce the sample count to output up to 2 MiB.');
          object[name] = make(child, name.length <= 128 ? name : '', depth + 1);
        }
        return object;
      }
      case 'array': {
        const item = rules.find((r) => r.items !== undefined)?.items ?? true;
        return Array.from({ length: depth ? 2 : sampleCount }, () => make(item, key, depth + 1));
      }
      case 'null':
        return null;
      case 'boolean':
        return random(2) === 1;
      case 'integer':
        return random(1000000) + 1;
      case 'number':
        return /id$|count|qty|quantity/i.test(key) ? random(10000) + 1 : random(100000) / 100;
      default:
        return text(key);
    }
  }
  const list = shape(rule).kind === 'array' ? rule : { type: 'array', items: rule };
  const result = JSON.stringify(make(list, '', 0));
  const doc = parse(result);
  const { issues } = validateCompiled(doc.root, { rule: list, refs }, indexDocument(result, doc));
  if (issues.length) throw Error('Could not make matching samples. ' + issues[0]);
  return doc;
}
