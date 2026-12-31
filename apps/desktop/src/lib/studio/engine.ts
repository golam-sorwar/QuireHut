import { type JsonDiffEntry } from '../exact_json';
import { defaults, parse, format, checkSize, bytes, path, indexDocument, limit, type Options, type Branch } from './document';
import { compare, readCsv, csv, table, jsonLines, transform, type RecipePreview, type Table } from './transform';
import { generateCodeFromJson } from './generate';
import { samples } from './samples';
import { schemaFor, validateStudioSchema } from './schema';
import { integerRange, model } from './models';

export const modes = ['Format', 'Tree', 'Compare', 'Convert', 'Generate Code', 'Graph', 'Table'] as const;
export type Mode = (typeof modes)[number];
export interface Request {
  source: string;
  secondary: string;
  mode: Mode;
  options: Options;
}
export function empty() {
  return {
    output: '',
    applied: '',
    error: '',
    schemaError: false,
    issues: [] as string[],
    locations: [] as number[],
    rows: [] as Branch[],
    recipePreview: null as RecipePreview | null,
    diffs: [] as JsonDiffEntry[],
    data: null as Table | null,
    valid: false,
    objects: 0,
    arrays: 0,
    depth: 0,
    size: 0,
    lines: 0,
    characters: 0,
    nativeConversion: false,
  };
}
export type Result = ReturnType<typeof empty>;
export function processDocument({ source, secondary, mode, options: o }: Request): Result {
  const r = empty();
  try {
    if (!source) return r;
    checkSize(source);
    r.size = bytes(source);
    r.lines = source.split(/\r\n?|\n/).length;
    for (const _ of source) r.characters++;
    if (mode === 'Convert' && o.from !== 'json') {
      if (o.from === 'csv') {
        r.output = readCsv(source, o);
        r.issues.push('CSV fields are read as strings.');
      } else if (o.from === 'jsonl') r.output = jsonLines(source, o);
      else r.nativeConversion = true;
      if (bytes(r.output) > limit * 4) throw Error('Output exceeds 8 MiB. Choose a smaller selection.');
      return r;
    }
    const doc = parse(source);
    const rows = indexDocument(source, doc);
    for (const row of rows) {
      if (row.kind === 'object') r.objects++;
      if (row.kind === 'array') r.arrays++;
      r.depth = Math.max(r.depth, row.depth);
      if (row.duplicate && r.issues.length < 50) {
        r.issues.push('“' + row.key.slice(0, 100) + '” is written more than once at ' + path(rows, row).slice(0, 180));
        r.locations.push(row.keyStart);
      }
    }
    r.rows = rows;
    r.valid = true;
    if (o.schema && mode === 'Format') {
      if (doc.repeated.length) throw Error('Resolve repeated keys before checking the local schema.');
      try {
        const feedback = validateStudioSchema(doc.root, o.schema, rows);
        r.issues = feedback.issues;
        r.locations = feedback.locations;
      } catch (e) {
        r.schemaError = true;
        const message = e instanceof Error ? e.message : String(e);
        r.error = message.startsWith('Schema · ') ? message : 'Schema · ' + message;
        return r;
      }
      if (r.issues.length) {
        r.error =
          'The document does not match the local schema.' + (r.issues.length === 50 ? ' Showing the first 50 issues.' : '');
        return r;
      }
    }
    if (mode === 'Compare' || mode === 'Generate Code') {
      const row = rows[o.scope];
      const input = row ? source.slice(row.start, row.end) : source;
      if (mode === 'Compare') {
        if (!secondary) return r;
        if (o.patch && o.compare === 'Semantic' && !o.matchKey && o.scope >= 0 && (!row || doc.repeated.length))
          throw Error('Choose a selection in a document with unique keys before making a patch.');
        Object.assign(r, compare(input, secondary, o));
        if (r.applied) {
          const range = row ?? rows[0]!;
          r.applied = source.slice(0, range.start) + r.applied + source.slice(range.end);
          indexDocument(r.applied, parse(r.applied));
        }
      } else {
        const data = row ? parse(input) : doc;
        if (data.repeated.length)
          throw Error('“' + data.repeated[0] + '” is written more than once. Resolve duplicate keys first.');
        const target = o.target.split(' ')[0]!.toLowerCase();
        if (o.target === 'JSON Schema') r.output = schemaFor(data.root);
        else if (['dart', 'typescript', 'php', 'sql'].includes(target)) {
          const made = generateCodeFromJson(input, target as Parameters<typeof generateCodeFromJson>[1], o.name, o);
          if (!made.ok) throw Error(made.error!);
          r.output = made.output;
          if (target === 'sql')
            r.issues.push('Review database ranges and keys. Missing fields become NULL and nested values become JSON text.');
          else if (target !== 'typescript')
            r.issues.push('Missing fields may become null. Check mixed types and large numbers before use.');
        } else {
          r.output = model(data.root, o);
          r.issues.push(
            'Sample model. Review optional fields, nested types, names and numeric ranges. ' +
              ((
                {
                  Java: 'Uses Jackson.',
                  Kotlin: 'Uses Gson.',
                  Rust: 'Uses serde and serde_json.',
                  Python: 'Keys are in field metadata.',
                } as Record<string, string>
              )[o.target] || ''),
          );
          // The type keeps the digits, but the standard features of the crate leave it out.
          if (r.output.includes('serde_json::value::RawValue'))
            r.issues.push('Turn on the raw_value feature of serde_json. It keeps long numbers as written.');
        }
        if (target === 'typescript' && data.tokens.some((t) => /^-?\d{16,}$/.test(t) && integerRange(t) !== 'safe'))
          r.issues.push('Use a lossless decoder for bigint fields. JSON.parse can round large integers.');
        else if (data.tokens.some((t) => /^-?\d{16}|^-?\d.*[eE]/.test(t)))
          r.issues.push('Large numbers may lose precision in the target runtime.');
      }
    } else if (mode === 'Convert' || mode === 'Table') {
      if (doc.repeated.length) throw Error('Resolve repeated keys before converting.');
      if (mode === 'Table' || o.to === 'csv') {
        const list = mode === 'Table' && o.scope >= 0 ? rows[o.scope] : undefined;
        if (mode === 'Table' && o.scope >= 0 && list?.kind !== 'array') throw Error('Choose a list in this document.');
        r.data = table(list ? parse(source.slice(list.start, list.end)).root : doc.root, o);
        r.output = csv(r.data, o);
        r.issues.push('CSV stores text. Missing cells are blank. Formula-like cells get a protective apostrophe.');
      } else if (o.to === 'jsonl') r.output = jsonLines(source, o);
      else if (o.to === 'transform' || o.to === 'samples') {
        const result =
          o.to === 'samples' ? { doc: samples(source, doc.root, o), preview: null } : transform(source, rows, o.recipe);
        r.output = format(result.doc, { ...defaults, indent: o.indent });
        if (bytes(r.output) > limit) throw Error('JSON preview exceeds 2 MiB. Choose fewer records or fields.');
        r.recipePreview = result.preview;
      } else r.nativeConversion = true;
    } else r.output = format(doc, o);
    if (bytes(r.output) > limit * 4) throw Error('Output exceeds 8 MiB. Choose a smaller selection.');
  } catch (e) {
    r.output = '';
    r.applied = '';
    r.error = e instanceof Error ? e.message : String(e);
  }
  return r;
}
