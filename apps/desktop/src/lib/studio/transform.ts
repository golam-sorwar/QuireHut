import { compactJson, compareJsonSemantic, type JsonNode, type JsonDiffEntry } from '../exact_json';
import { parse, format, endings, bytes, indexDocument, type Branch, type Options, limit } from './document';
import { reviewPatch } from './patch';
import { query } from './query';

export const stepLimit = 8;
export type Step = { op: 'expand' | 'unpack' | 'remove'; from: string };
export type Recipe = { records: string; steps?: Step[]; fields: { from: string; name: string }[] };
export type RecipePreview = {
  choices: { from: string; name: string; op?: Step['op'] }[];
  counts: number[];
  skipped: number;
};

function checkPointer(from: string, label: string) {
  if (!from.startsWith('/') || /~(?![01])|[\r\n]/.test(from) || from.length > 512 || from.split('/').length > 33)
    throw Error(`${label}: use a JSON Pointer like /customer/name with up to 32 parts and 512 characters.`);
}

export function readRecipe(text: string): Recipe {
  if (text.length > 65536) throw Error('Shorten the recipe to 65,536 characters or fewer.');
  if (parse(text).repeated.length) throw Error('Use unique keys in the recipe.');
  const recipe = JSON.parse(text.replace(/^\uFEFF/, '')) as Recipe;
  if (
    typeof recipe?.records !== 'string' ||
    /[\r\n]/.test(recipe.records) ||
    !Array.isArray(recipe.fields) ||
    Object.keys(recipe).some((key) => !['records', 'steps', 'fields'].includes(key))
  )
    throw Error('A recipe needs a record path (records), optional steps and a list of fields (fields).');
  query(recipe.records, [], '');
  if (recipe.steps !== undefined) {
    if (!Array.isArray(recipe.steps) || recipe.steps.length > stepLimit) throw Error(`Choose up to ${stepLimit} steps.`);
    for (const [i, step] of recipe.steps.entries()) {
      if (typeof step?.from !== 'string' || !['expand', 'unpack', 'remove'].includes(step.op) || Object.keys(step).length !== 2)
        throw Error(`Step ${i + 1}: use only op (expand, unpack or remove) and from.`);
      checkPointer(step.from, `Step ${i + 1}`);
    }
  }
  if (recipe.fields.length > 32) throw Error('Choose up to 32 fields.');
  const names = new Set<string>();
  for (const [i, field] of recipe.fields.entries()) {
    if (typeof field?.from !== 'string' || typeof field.name !== 'string' || Object.keys(field).length !== 2)
      throw Error(`Field ${i + 1}: use only from and name.`);
    if (!field.name.trim() || names.has(field.name) || field.name.length > 128 || /[\r\n]/.test(field.name))
      throw Error(`Field ${i + 1}: choose a unique output name of up to 128 characters.`);
    names.add(field.name);
    checkPointer(field.from, `Field ${i + 1}`);
  }
  return recipe;
}

function keys(from: string) {
  return from
    .slice(1)
    .split('/')
    .map((key) => key.replaceAll('~1', '/').replaceAll('~0', '~'));
}

// Offer paths from the reshaped record, not the original list or the final projection.
function choices(rows: Branch[], record: Branch) {
  const fields: RecipePreview['choices'] = [];
  const paths = new Map([[record.id, '']]);
  for (let i = record.id + 1; i <= Math.min(record.last, record.id + 100); i++) {
    const row = rows[i]!;
    const parent = paths.get(row.parent);
    if (parent === undefined || row.depth - record.depth > 32 || row.key.length > 512 || /[\r\n]/.test(row.key)) continue;
    const from = parent + '/' + row.key.replaceAll('~', '~0').replaceAll('/', '~1');
    if (from.length > 512) continue;
    paths.set(i, from);
    const op = row.kind === 'array' ? 'expand' : row.keyStart < 0 ? undefined : row.kind === 'object' ? 'unpack' : 'remove';
    fields.push({ from, name: row.key.slice(0, 128), op });
  }
  return fields;
}

// Read only indexed source ranges. Even a repeated selection keeps the original digits and escapes.
export function transform(source: string, rows: Branch[], text: string) {
  const { records, fields, steps = [] } = readRecipe(text);
  let hits = query(records, rows, source);
  if (!hits.length) throw Error('No records found. Check the record path.');
  const preview: RecipePreview = { choices: [], counts: [], skipped: 0 };
  let budget = 300000;
  function find(row: Branch, path: string[], label: string) {
    for (const key of path) {
      let id = row.id + 1;
      while (id <= row.last) {
        if (--budget < 0) throw Error('Too many field checks. Choose fewer fields or records.');
        if (rows[id]!.key === key) break;
        id = rows[id]!.last + 1;
      }
      if (id > row.last) throw Error(`${label} is missing. Check its path.`);
      row = rows[id]!;
    }
    return row;
  }
  const mappings = fields.map(({ from, name }) => ({ path: keys(from), prefix: JSON.stringify(name) + ':' }));
  function stage(step?: Step) {
    const path = step ? keys(step.from) : [];
    const output: string[] = [];
    let length = 1,
      count = 1,
      number = 0;
    function reserve(values: number, chars: number) {
      if ((count += values) > 100000) throw Error('Reduce the selection to output up to 100,000 values.');
      if ((length += chars + 1) > limit) throw Error('Reduce the selection to output up to 2 MiB.');
    }
    function record(row: Branch) {
      number++;
      if (row.kind !== 'object') throw Error(`Record ${number}: choose objects or lists of objects.`);
      const size = row.last - row.id + 1;
      if (!step) {
        if (number === 1) preview.choices = choices(rows, row);
        if (!mappings.length) {
          reserve(size, row.end - row.start);
          output.push(source.slice(row.start, row.end));
          return;
        }
        count++;
        length += 2;
        const values = mappings.map(({ path, prefix }, i) => {
          const value = find(row, path, `Record ${number}: field ${i + 1}`);
          reserve(value.last - value.id + 1, prefix.length + value.end - value.start);
          return prefix + source.slice(value.start, value.end);
        });
        output.push('{' + values.join(',') + '}');
        return;
      }
      const value = find(row, path, `Record ${number}: field`);
      const retained = size - (value.last - value.id + 1);
      function replace(start: number, end: number, replacement: string, added: number) {
        reserve(retained + added, start - row.start + replacement.length + row.end - end);
        output.push(source.slice(row.start, start) + replacement + source.slice(end, row.end));
      }
      if (step.op === 'expand') {
        if (value.kind !== 'array') throw Error(`Record ${number}: choose a list to expand.`);
        if (!value.count) preview.skipped++;
        for (let i = value.id + 1; i <= value.last; i = rows[i]!.last + 1) {
          const item = rows[i]!;
          replace(value.start, value.end, source.slice(item.start, item.end), item.last - item.id + 1);
        }
        return;
      }
      const parent = rows[value.parent]!;
      if (parent.kind !== 'object') throw Error(`Record ${number}: choose a field of an object.`);
      if (step.op === 'unpack') {
        if (value.kind !== 'object') throw Error(`Record ${number}: choose an object to unpack.`);
        if (value.count) {
          replace(value.keyStart, value.end, source.slice(value.start + 1, value.end - 1), value.last - value.id);
          return;
        }
      }
      // Remove one adjacent separator, including when an empty object contributes no keys.
      const last = value.last === parent.last;
      const start = last && parent.count > 1 ? source.lastIndexOf(',', value.keyStart) : value.keyStart;
      replace(start, last ? value.end : rows[value.last + 1]!.keyStart, '', 0);
    }
    for (const hit of hits) {
      if (hit.kind === 'array') {
        for (let i = hit.id + 1; i <= hit.last; i = rows[i]!.last + 1) record(rows[i]!);
      } else record(hit);
    }
    if (!output.length) throw Error(number ? 'All selected lists are empty.' : 'The selected list has no records.');
    preview.counts.push(number);
    const result = '[' + output.join(',') + ']';
    const doc = parse(result);
    if (doc.repeated.length) throw Error('Unpacking creates a repeated name. Choose a different field.');
    return { result, doc };
  }
  for (const [i, step] of steps.entries()) {
    try {
      const { result, doc } = stage(step);
      source = result;
      rows = indexDocument(source, doc);
      hits = [rows[0]!];
    } catch (e) {
      throw Error(`Step ${i + 1} · ${e instanceof Error ? e.message : String(e)}`);
    }
  }
  return { doc: stage().doc, preview };
}

export type CellKind = JsonNode['kind'] | 'missing';
export type Table = { columns: string[]; rows: string[][]; kinds?: CellKind[][] };
export function table(root: JsonNode, options: Options): Table {
  let expanded = 0;
  const items = root.kind === 'array' ? root.items : [root];
  if (!items.length) throw Error('Provide at least one record.');
  const names = new Set<string>();
  const rows = items.map((item) => {
    if (item.kind !== 'object') throw Error('Choose an object or an array of records.');
    const row = new Map<string, JsonNode>();
    const add = (name: string, value: JsonNode) => {
      if ((expanded += name.length) > limit * 2) throw Error('Flattened keys exceed the display limit.');
      if (options.flatten && value.kind === 'object' && value.entries.length) {
        for (const [k, v] of value.entries) add(name + '.' + k, v);
        return;
      }
      if (row.has(name)) throw Error('Two columns share a name. Check duplicate keys or turn off flattening.');
      names.add(name);
      row.set(name, value);
    };
    item.entries.forEach(([k, v]) => add(k, v));
    return row;
  });
  if (!names.size || names.size > 1024 || rows.length * names.size > 250000)
    throw Error('Choose 1–1,024 fields and up to 250,000 cells.');
  const columns = [...names];
  return {
    columns,
    kinds: rows.map((r) => columns.map((c) => r.get(c)?.kind ?? 'missing')),
    rows: rows.map((r) =>
      columns.map((c) => {
        const value = r.get(c);
        if (!value) return '';
        return value.kind === 'string' ? value.value : value.kind === 'null' ? options.nullText : compactJson(value);
      }),
    ),
  };
}
export function csv(data: Table, o: Options) {
  let budget = 0;
  const cell = (value: string) => {
    // Spreadsheet programs may evaluate cells even when the file quotes them.
    const safe = /^[\s\uFEFF]*[=+@-]|^[\t\r\n]/.test(value) && !/^-[0-9]+(?:\.[0-9]+)?$/.test(value) ? "'" + value : value;
    budget += safe.length + 3;
    if (budget > limit * 4) throw Error('CSV output is too large.');
    return '"' + safe.replaceAll('"', '""') + '"';
  };
  // Apply the chosen ending only at record boundaries so embedded breaks inside fields stay intact.
  const eol = o.eol === 'CRLF' ? '\r\n' : '\n';
  const rows = (o.header ? [data.columns, ...data.rows] : data.rows).map((row) => row.map(cell).join(o.delimiter));
  return rows.join(eol) + (o.newline ? eol : '');
}
export function readCsv(text: string, o: Options) {
  const lines: string[][] = [];
  let field = '',
    row: string[] = [],
    quoted = false,
    closed = false,
    cells = 0;
  for (let i = 0; i <= text.length; i++) {
    const c = text[i];
    if (quoted) {
      if (c === '"') {
        if (text[i + 1] === '"') {
          field += '"';
          i++;
        } else {
          quoted = false;
          closed = true;
        }
      } else if (c === undefined) throw Error('Close the quoted CSV field.');
      else field += c;
    } else if (c === o.delimiter || c === '\n' || c === '\r' || c === undefined) {
      if (c === undefined && !row.length && !field && !closed) break;
      if (++cells > 250000) throw Error('CSV supports up to 250,000 cells.');
      row.push(field);
      field = '';
      closed = false;
      if (c !== o.delimiter) {
        lines.push(row);
        row = [];
        if (c === '\r' && text[i + 1] === '\n') i++;
      }
    } else if (closed || (c === '"' && field)) throw Error('Unexpected quote or text after a CSV field.');
    else if (c === '"') quoted = true;
    else field += c;
  }
  const keys = o.header ? lines.shift() : lines[0]?.map((_, i) => 'column' + (i + 1));
  if (!keys || !lines.length || keys.some((k) => !k) || new Set(keys).size !== keys.length)
    throw Error('Use distinct, non-empty columns and at least one data row.');
  for (const r of lines) if (r.length !== keys.length) throw Error('Each row needs the same number of columns.');
  const encode = (value: string) => {
    const raw = JSON.stringify(value);
    return o.unicode === 'Escape'
      ? raw.replace(/[^\x00-\x7f]/g, (c) => '\\u' + c.charCodeAt(0).toString(16).padStart(4, '0'))
      : raw;
  };
  const min = o.layout === 'Minify',
    pretty = o.layout === 'Beautify';
  const unit = o.indent === 0 ? '\t' : ' '.repeat(Math.min(8, Math.max(1, o.indent || 2)));
  const space = min ? '' : ' ';
  const eol = o.eol === 'CRLF' ? '\r\n' : '\n';
  const arrOpen = pretty ? '[' + eol + unit : '[';
  const arrClose = (pretty ? eol + ']' : ']') + (o.newline ? eol : '');
  const rowSep = pretty ? ',' + eol + unit : ',' + space;
  const rowOpen = pretty ? '{' + eol + unit + unit : '{';
  const rowClose = pretty ? eol + unit + '}' : '}';
  const propSep = pretty ? ',' + eol + unit + unit : ',' + space;
  const keyPrefixes = keys.map((k) => encode(k) + ':' + space);
  // Check structural and repeated-key bytes up front so oversized output fails before allocating every row.
  const fixedRowBytes = rowOpen.length + rowClose.length + propSep.length * (keys.length - 1) + bytes(keyPrefixes.join(''));
  let budget = arrOpen.length + arrClose.length + fixedRowBytes * lines.length + rowSep.length * (lines.length - 1);
  if (budget + lines.length * keys.length * 2 > limit * 4) throw Error('Output exceeds 8 MiB. Choose a smaller selection.');
  const outRows: string[] = new Array(lines.length);
  for (let r = 0; r < lines.length; r++) {
    const cols = lines[r]!;
    let rowText = rowOpen;
    for (let c = 0; c < keys.length; c++) {
      if (c) rowText += propSep;
      const val = encode(cols[c]!);
      budget += val.length;
      if (budget > limit * 4) throw Error('Output exceeds 8 MiB. Choose a smaller selection.');
      rowText += keyPrefixes[c]! + val;
    }
    outRows[r] = rowText + rowClose;
  }
  const out = arrOpen + outRows.join(rowSep) + arrClose;
  if (bytes(out) > limit * 4) throw Error('Output exceeds 8 MiB. Choose a smaller selection.');
  return out;
}
export function jsonLines(text: string, o: Options) {
  if (o.from === 'jsonl') {
    const lines = text.replace(/\r?\n$/, '').split(/\r?\n/);
    if (lines.length > 100000) throw Error('Use up to 100,000 lines.');
    for (const [i, s] of lines.entries())
      try {
        parse(s);
      } catch (e) {
        throw Error('Record ' + (i + 1) + ' · ' + (e instanceof Error ? e.message : String(e)));
      }
    return format(parse('[' + lines.join(',') + ']'), o);
  }
  const node = parse(text).root;
  if (node.kind !== 'array' || !node.items.length) throw Error('Provide a non-empty array for JSON Lines.');
  return endings(node.items.map(compactJson).join('\n'), o);
}
function keyed(root: JsonNode, key: string) {
  if (root.kind !== 'array') throw Error('Matching by key needs two arrays of objects.');
  const seen = new Set<string>();
  const entries = root.items.map((item) => {
    const id = item.kind === 'object' ? item.entries.find(([name]) => name === key)?.[1] : undefined;
    if (!id || !['string', 'number'].includes(id.kind)) throw Error('Every record needs a string or number for the match key.');
    const label = compactJson(id);
    if (label.length > 128) throw Error('Use a shorter matching field.');
    if (seen.has(label)) throw Error('The match key must be unique.');
    seen.add(label);
    return JSON.stringify(label) + ':' + compactJson(item);
  });
  return '{' + entries.join(',') + '}';
}
export function compare(left: string, right: string, o: Options) {
  const a = parse(left);
  let b;
  try {
    b = parse(right);
  } catch (e) {
    throw Error('Right input · ' + (e instanceof Error ? e.message : String(e)));
  }
  let diffs: JsonDiffEntry[] = [];
  const semantic = o.compare === 'Semantic';
  if (semantic) {
    if (a.repeated.length || b.repeated.length)
      throw Error('A repeated key makes semantic comparison ambiguous. Choose As written.');
    // Each difference carries a complete pointer. Bound repeated path prefixes before expanding them.
    for (const doc of [a, b]) {
      let budget = 0;
      function count(n: JsonNode, len: number) {
        if ((budget += len) > limit * 4) throw Error('Paths are too large to compare. Choose a subtree.');
        if (n.kind === 'object') for (const [k, v] of n.entries) count(v, len + k.length + 1);
        else if (n.kind === 'array') for (const v of n.items) count(v, len + 7);
      }
      count(doc.root, 0);
    }
    const result = compareJsonSemantic(
      o.matchKey ? keyed(a.root, o.matchKey) : left,
      o.matchKey ? keyed(b.root, o.matchKey) : right,
    );
    if (!result.ok) throw Error(result.error);
    diffs = result.diffs;
    if (o.patch && !o.matchKey) return reviewPatch(a.root, b.root, diffs, o.mergePatch);
  } else {
    const x = o.ignoreSpace ? a.tokens : left.split('\n', 100001),
      y = o.ignoreSpace ? b.tokens : right.split('\n', 100001);
    if (Math.max(x.length, y.length) > 100000) throw Error('Compare up to 100,000 lines or tokens at once.');
    for (let i = 0; i < Math.max(x.length, y.length); i++) {
      if (x[i] !== y[i])
        diffs.push({
          kind: x[i] === undefined ? 'added' : y[i] === undefined ? 'removed' : 'changed',
          path: (o.ignoreSpace ? 'Token ' : 'Line ') + (i + 1),
          left: x[i],
          right: y[i],
        });
    }
  }
  const output = diffs.length
    ? diffs
        .flatMap((d) => {
          const label = d.path || '(root)';
          return [
            ...(d.left === undefined ? [] : ['- ' + label + ': ' + d.left]),
            ...(d.right === undefined ? [] : ['+ ' + label + ': ' + d.right]),
          ];
        })
        .join('\n')
    : 'No differences.';
  return { output, diffs, applied: '' };
}
