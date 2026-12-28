import { readJson } from '@/lib/exact_json';

/** What a GraphQL server says about itself, and the text to ask it with. */
type Shape = { kind: string; name?: string | null; ofType?: Shape | null };
type Argument = { name: string; type: Shape };
type Raw = {
  kind: string;
  name: string;
  description?: string | null;
  fields?: { name: string; description?: string | null; args?: Argument[]; type: Shape }[] | null;
  inputFields?: (Argument & { description?: string | null })[] | null;
  enumValues?: { name: string; description?: string | null }[] | null;
};
export type Entry = {
  group: 'Query' | 'Mutation' | 'Type';
  name: string;
  about: string;
  takes: string;
  gives: string;
  /** The lines shown when the entry is opened. */
  parts: { name: string; type: string; about: string }[];
  /** What to put into the body, for an entry that can be asked for. */
  text: string;
};

const depth = 7;
const shape = 'kind name ' + 'ofType { kind name '.repeat(depth - 1) + '}'.repeat(depth - 1);
/** The standard question that every GraphQL server knows. Some servers turn it off. */
export const question = `query Schema {
  __schema {
    queryType { name }
    mutationType { name }
    types {
      kind
      name
      description
      fields { name description args { name type { ${shape} } } type { ${shape} } }
      inputFields { name description type { ${shape} } }
      enumValues { name description }
    }
  }
}`;

const limit = 5000;
function written(type: Shape | null | undefined, left = depth): string {
  if (!type || !left) return '…';
  if (type.kind === 'NON_NULL') return written(type.ofType, left - 1) + '!';
  if (type.kind === 'LIST') return '[' + written(type.ofType, left - 1) + ']';
  return type.name ?? '…';
}
const bare = (type: Shape) => written(type).replace(/[[\]!]/g, '');

/** How many braces are open at the end of a text. Those in comments and strings do not count. */
const openBraces = (text: string) =>
  (text.replace(/"""[^]*?(?:"""|$)|"(?:[^"\\\n]|\\.)*"?|#.*/g, '').match(/[{}]/g) ?? []).reduce(
    (n, brace) => (brace === '{' ? n + 1 : Math.max(0, n - 1)),
    0,
  );
/** Where a field goes in a question, and with which spaces: at the cursor, or before the last brace when the cursor is outside. */
export function placeField(source: string, from: number, to: number, field: string) {
  let open = openBraces(source.slice(0, from));
  const last = source.lastIndexOf('}');
  if (!open && last >= 0) {
    open = 1;
    to = last;
    from = source.slice(0, last).trimEnd().length;
  }
  const before = source.slice(source.lastIndexOf('\n', from - 1) + 1, from),
    after = source.slice(to);
  const pad = '  '.repeat(open);
  const text = field.replaceAll('\n', '\n' + pad.slice(2));
  const lead = before.trim() ? '\n' + pad : before ? '' : pad;
  const tail = /^[^\S\n]*(?:\n|$)/.test(after) ? '' : '\n' + (/^\s*\}/.test(after) ? pad.slice(2) : pad);
  return { from, to, text: lead + text, tail };
}

/** Reads the answer to `question`. Gives nothing when it does not describe a server. */
export function readSchema(body: string): Entry[] | null {
  try {
    // The careful reader limits how deep a document from a server may go.
    if (!readJson(body).ok) return null;
    const schema = JSON.parse(body).data.__schema;
    const types = (schema.types as Raw[]).filter((t) => !t.name.startsWith('__')).slice(0, limit);
    const known = new Map(types.map((t) => [t.name, t]));
    const scalar = (type: Shape) => ['SCALAR', 'ENUM'].includes(known.get(bare(type))?.kind ?? 'SCALAR');
    const example = (type: Shape) => {
      if (type.kind !== 'NON_NULL') return '';
      const text = written(type);
      if (text.startsWith('[')) return '[]';
      const target = known.get(bare(type));
      if (target?.kind === 'ENUM') return target.enumValues?.[0]?.name ?? '';
      if (target?.kind === 'INPUT_OBJECT') return '{}';
      return { Int: '1', Float: '1.0', Boolean: 'true' }[bare(type)] ?? '""';
    };
    const parts = (t: Raw | undefined) => [
      ...(t?.fields ?? []).map((f) => ({ name: f.name, type: written(f.type), about: f.description ?? '' })),
      ...(t?.inputFields ?? []).map((f) => ({ name: f.name, type: written(f.type), about: f.description ?? '' })),
      ...(t?.enumValues ?? []).map((f) => ({ name: f.name, type: '', about: f.description ?? '' })),
    ];
    const out: Entry[] = [];
    const roots = [
      ['Query', schema.queryType?.name],
      ['Mutation', schema.mutationType?.name],
    ] as const;
    for (const [group, root] of roots)
      for (const field of known.get(root)?.fields ?? []) {
        const args = field.args ?? [];
        const needed = args.map((a) => [a.name, example(a.type)]).filter(([, value]) => value);
        const plain = (known.get(bare(field.type))?.fields ?? []).filter((f) => scalar(f.type) && !f.args?.length).slice(0, 8);
        out.push({
          group,
          name: field.name,
          about: field.description ?? '',
          takes: args.map((a) => a.name + ': ' + written(a.type)).join(', '),
          gives: written(field.type),
          parts: parts(known.get(bare(field.type))),
          text:
            field.name +
            (needed.length ? '(' + needed.map(([name, value]) => name + ': ' + value).join(', ') + ')' : '') +
            (scalar(field.type) ? '' : ' {\n    ' + (plain.map((f) => f.name).join('\n    ') || '__typename') + '\n  }'),
        });
      }
    for (const type of types) {
      if (type.kind === 'SCALAR' || roots.some(([, root]) => root === type.name)) continue;
      out.push({
        group: 'Type',
        name: type.name,
        about: type.description ?? '',
        takes: '',
        gives: '',
        parts: parts(type),
        text: '',
      });
    }
    return out.length ? out : null;
  } catch {
    return null;
  }
}
