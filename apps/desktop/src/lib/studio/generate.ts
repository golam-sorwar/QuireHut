import { defaults, type Options } from './document';
import { compactJson, readJson, type JsonNode } from '../exact_json';
import { childName, integerRange } from './models';
/** Rows times fields. Above this the text would be too large to show. */
const MOST_CELLS = 1_000_000;

type Kind = 'int' | 'float' | 'bool' | 'string' | 'array' | 'object';

interface RecordField {
  name: string;
  /** Some records do not have it. */
  missing: boolean;
  /** Some records hold null. */
  empty: boolean;
  kinds: Set<Kind>;
  /** An integer that a JavaScript number cannot safely hold. */
  wide: boolean;
  /** A whole number that does not fit in 64 bits. */
  long: boolean;
  /** The most digits before and after the point. */
  whole: number;
  fraction: number;
}

/** The digits of a number before and after its point, with its exponent worked in. */
function digitsOf(text: string): [whole: number, fraction: number] {
  const [, before = '', after = '', power = '0'] = /^-?(\d+)(?:\.(\d+))?(?:e([+-]?\d+))?$/i.exec(text) ?? [];
  const digits = (before + after).replace(/0+$/, '');
  const leading = digits.length - digits.replace(/^0+/, '').length;
  const point = before.length + Number(power);
  return digits ? [Math.max(0, point - leading), Math.max(0, digits.length - point)] : [0, 0];
}

function fieldOf(name: string, values: (JsonNode | undefined)[]): RecordField {
  const field: RecordField = {
    name,
    missing: false,
    empty: false,
    kinds: new Set(),
    wide: false,
    long: false,
    whole: 0,
    fraction: 0,
  };
  for (const value of values) {
    if (!value) field.missing = true;
    else if (value.kind === 'null') field.empty = true;
    else if (value.kind === 'boolean') field.kinds.add('bool');
    else if (value.kind !== 'number') field.kinds.add(value.kind);
    else if (/^-?\d+$/.test(value.text)) {
      field.kinds.add('int');
      field.whole = Math.max(field.whole, digitsOf(value.text)[0]);
      const range = integerRange(value.text);
      field.wide ||= range !== 'safe';
      field.long ||= range === 'large';
    } else {
      const [whole, fraction] = digitsOf(value.text);
      field.kinds.add('float');
      field.whole = Math.max(field.whole, whole);
      field.fraction = Math.max(field.fraction, fraction);
    }
  }
  return field;
}

/** A column for numbers that are not all 64-bit integers. A plain NUMERIC holds only ten whole digits in MySQL. */
function sqlNumeric(field: RecordField, dialect: string): string {
  if (dialect === 'SQLite' && field.long) return 'TEXT';
  if (dialect !== 'MySQL') return 'NUMERIC';
  // A DOUBLE rounds whole numbers over 53 bits.
  if (!field.wide) return 'DOUBLE';
  if (!field.kinds.has('float')) return field.whole > 65 ? 'TEXT' : 'DECIMAL(65, 0)';
  // MySQL holds 65 digits, of which up to 30 come after the point.
  const places = Math.min(30, 65 - field.whole);
  return places < field.fraction || places < 0 ? 'TEXT' : `DECIMAL(65, ${places})`;
}

/** A name that may be used as it is, once, in the generated language. */
function identifier(name: string, unwanted: RegExp, reserved: ReadonlySet<string>, used: Set<string>): string {
  let plain = name.replace(unwanted, '_').replace(/^_+/, '') || 'field';
  if (/^\d/.test(plain)) plain = `field${plain}`;
  if (reserved.has(plain)) plain = `${plain}_`;
  let free = plain;
  for (let n = 2; used.has(free); n += 1) free = `${plain}${n}`;
  used.add(free);
  return free;
}

const DART_RESERVED = new Set(
  (
    'assert async await break case catch class const continue default do else enum extends false final finally for if in ' +
    'is new null rethrow return super switch this throw true try var void when while with yield ' +
    'int double num bool String List Map Object BigInt dynamic hashCode runtimeType toString noSuchMethod'
  ).split(' '),
);
const TYPE_WORDS = new Set(
  (
    'abstract arguments as async await boolean break case catch class const continue debugger declare default delete do else enum ' +
    'eval export extends false finally for from function if implements import in instanceof interface let module namespace new null ' +
    'number object package private protected public return static string super switch symbol this throw true try typeof var void ' +
    'while with yield any bigint never undefined unknown'
  ).split(' '),
);
const PHP_TYPES = new Set(
  (
    'and array callable clone die echo elseif empty enddeclare endfor endforeach endif endswitch endwhile exit final float foreach ' +
    'global goto include include_once insteadof int isset iterable list match mixed or parent print readonly require require_once ' +
    'self trait unset use xor bool resource numeric __halt_compiler fn yield'
  ).split(' '),
);
const DART_TYPES = new Set(
  (
    'abstract as base covariant deferred export extension external factory Function get hide implements import interface late ' +
    'library mixin Never Null on operator part required sealed set show static typedef _'
  ).split(' '),
);
const PHP_RESERVED = new Set(['this', 'GLOBALS']);

const typeScript = (field: RecordField): string => {
  const names: Record<Kind, string> = {
    int: field.wide ? 'bigint' : 'number',
    float: 'number',
    bool: 'boolean',
    string: 'string',
    array: 'unknown[]',
    object: 'object',
  };
  const types = new Set([...field.kinds].map((k) => names[k]));
  if (field.empty) types.add('null');
  return [...types].join(' | ');
};

function dartType(field: RecordField): string {
  const kinds = new Set(field.kinds);
  let type = 'Object';
  if (kinds.has('float') && [...kinds].every((k) => k === 'int' || k === 'float')) type = kinds.has('int') ? 'num' : 'double';
  else if (kinds.size === 1) {
    const [only] = kinds;
    type = {
      int: field.long ? 'BigInt' : 'int',
      float: 'double',
      bool: 'bool',
      string: 'String',
      array: 'List<dynamic>',
      object: 'Map<String, dynamic>',
    }[only!];
  }
  const optional = field.missing || field.empty || !kinds.size;
  return type + (optional ? '?' : '');
}

function phpType(field: RecordField): string {
  const kinds = new Set(field.kinds);
  if (kinds.has('float')) kinds.delete('int');
  const names: Record<Kind, string> = {
    int: 'int',
    float: 'float',
    bool: 'bool',
    string: 'string',
    array: 'array',
    object: 'array',
  };
  const types = [...new Set([...kinds].map((k) => names[k]))];
  if (!types.length) return 'mixed';
  if (!field.missing && !field.empty) return types.join('|');
  return types.length === 1 ? `?${types[0]}` : `${types.join('|')}|null`;
}

const sqlText = (text: string) => `'${text.replace(/'/g, "''")}'`;

function sqlValue(value: JsonNode | undefined, dialect: string, asText = false): string {
  if (!value || value.kind === 'null') return 'NULL';
  // MySQL would round a longer number before it reaches a text column.
  if (asText && value.kind === 'number') return sqlText(value.text);
  // SQLite reads a longer integer as a floating point number, so its digits go in as text.
  if (value.kind === 'number')
    return dialect === 'SQLite' && /^-?\d+$/.test(value.text) && integerRange(value.text) === 'large'
      ? sqlText(value.text)
      : value.text;
  if (value.kind === 'boolean') return value.value ? 'TRUE' : 'FALSE';
  return sqlText(value.kind === 'string' ? value.value : compactJson(value));
}

export function generateCodeFromJson(
  input: string,
  target: 'typescript' | 'dart' | 'php' | 'sql',
  typeName = 'RecordItem',
  options: Options = defaults,
  depth = 0,
): { ok: boolean; output: string; error: string | null } {
  const refuse = (error: string) => ({ ok: false, output: '', error });
  if (depth > 16 || typeName.length > 160) return refuse('Shorten the model name or select a smaller subtree.');
  const read = readJson(input);
  if (!read.ok) return refuse(read.error);
  const rows = read.root.kind === 'array' ? read.root.items : [read.root];
  if (!rows.length) return refuse('Provide a JSON object or an array of objects.');
  const records: Map<string, JsonNode>[] = [];
  for (const [i, row] of rows.entries()) {
    if (row.kind !== 'object') {
      return refuse(
        read.root.kind === 'array'
          ? `Item ${i + 1} is not an object, so nothing was generated.`
          : 'Provide a JSON object or an array of objects.',
      );
    }
    const record = new Map<string, JsonNode>();
    for (const [name, value] of row.entries) {
      if (record.has(name)) return refuse(`“${name}” is written more than once in one object. Remove the repeat first.`);
      record.set(name, value);
    }
    records.push(record);
  }
  const names = new Set(records.flatMap((record) => [...record.keys()]));
  if (!names.size) return refuse('The records have no fields.');
  if (records.length * names.size > MOST_CELLS) return refuse('There are too many records and fields to show at once.');
  if (read.repeated.length) return refuse('Resolve duplicate fields before generating code.');
  if (names.size > 1000 || [...names].some((n) => n.length > 1024)) return refuse('Choose fewer or shorter fields.');
  const fields = [...names].map((name) =>
    fieldOf(
      name,
      records.map((record) => record.get(name)),
    ),
  );
  if (target === 'php' || target === 'dart') {
    if (fields.some((f) => f.wide && f.kinds.has('float')))
      return refuse('This field mixes large integers and decimals. Choose a narrower sample.');
    if (
      (target === 'php' || options.methods) &&
      read.tokens.some((token) => /^-?\d{19,}$/.test(token) && integerRange(token) === 'large')
    )
      return refuse('An integer exceeds the signed 64-bit range. Choose Python or Java.');
  }
  const cleaned = typeName.replace(/[^A-Za-z0-9_]/g, '') || 'RecordItem';
  const reserved =
    target === 'dart'
      ? DART_RESERVED.has(cleaned) || DART_TYPES.has(cleaned)
      : target === 'php'
        ? TYPE_WORDS.has(cleaned.toLowerCase()) || PHP_TYPES.has(cleaned.toLowerCase())
        : TYPE_WORDS.has(cleaned);
  const safeName = /^\d/.test(cleaned) ? `T${cleaned}` : reserved ? `${cleaned}Item` : cleaned;
  const done = (output: string) => ({ ok: true, output, error: null });

  const casing = (key: string) =>
    options.casing === 'camelCase'
      ? key.replace(/[_ -]+(\w)/g, (_, x: string) => x.toUpperCase()).replace(/^[A-Z]/, (x) => x.toLowerCase())
      : options.casing === 'snake_case'
        ? key
            .replace(/([a-z])([A-Z])/g, '$1_$2')
            .replace(/[- ]/g, '_')
            .toLowerCase()
        : key;
  const children: string[] = [];
  const models = new Map<string, { name: string; array: boolean; nullableItem: boolean }>();
  const items = new Map<string, RecordField>();
  if (options.nested && target !== 'sql') {
    for (const [i, f] of fields.entries()) {
      if (f.kinds.size !== 1 || (!f.kinds.has('array') && !f.kinds.has('object'))) continue;
      const values = records.flatMap((r) => {
        const n = r.get(f.name);
        return !n || n.kind === 'null' ? [] : n.kind === 'array' ? n.items : [n];
      });
      const present = values.filter((v) => v.kind !== 'null');
      if (!present.every((n) => n.kind === 'object') || !present.some((n) => n.kind === 'object' && n.entries.length)) {
        if (f.kinds.has('array') && values.length && target !== 'php') {
          const element = fieldOf(f.name, values);
          if (target === 'dart' && element.wide && element.kinds.has('float'))
            return refuse('This list mixes large integers and decimals. Choose a narrower sample.');
          items.set(f.name, element);
        }
        continue;
      }
      const name = childName(safeName, f.name, i);
      const child = generateCodeFromJson('[' + present.map(compactJson).join(',') + ']', target, name, options, depth + 1);
      if (!child.ok) return child;
      models.set(f.name, { name, array: f.kinds.has('array'), nullableItem: present.length !== values.length });
      children.push(child.output);
    }
  }
  const append = (model: string) => done([model, ...children].join('\n\n'));
  if (target === 'typescript') {
    const lines = fields.map((f) => {
      const key = /^[A-Za-z_$][\w$]*$/.test(f.name) ? f.name : JSON.stringify(f.name);
      const model = models.get(f.name);
      const element = items.get(f.name);
      let type = model ? model.name + (model.nullableItem ? ' | null' : '') : element ? typeScript(element) : typeScript(f);
      if (model?.array || element) type = (type.includes(' | ') ? '(' + type + ')' : type) + '[]';
      if ((model || element) && f.empty) type += ' | null';
      return '  ' + (options.immutable ? 'readonly ' : '') + key + (f.missing ? '?' : '') + ': ' + type + ';';
    });
    return append(
      'export ' +
        (options.alias ? 'type ' : 'interface ') +
        safeName +
        (options.alias ? ' =' : '') +
        ' {\n' +
        lines.join('\n') +
        '\n}' +
        (options.alias ? ';' : ''),
    );
  }
  // Where a name had to change, the one in the data is noted above it.
  const note = (name: string, used: string) =>
    name === used ? '' : `  // JSON key: ${JSON.stringify(name).replace(/\?>/g, '? >')}\n`;
  if (target === 'dart') {
    const used = new Set<string>([safeName, 'fromJson', 'toJson', 'copyWith']);
    const named = fields.map((f) => ({ f, name: identifier(casing(f.name), /[^A-Za-z0-9_$]/g, DART_RESERVED, used) }));
    const types = named.map(({ f }) => {
      const model = models.get(f.name);
      const element = items.get(f.name);
      const type = model ? model.name + (model.nullableItem ? '?' : '') : element ? dartType(element) : '';
      if (!type) return dartType(f);
      return (model?.array || element ? 'List<' + type + '>' : type) + (f.missing || f.empty ? '?' : '');
    });
    const lines = named.map(({ f, name }, i) => note(f.name, name) + '  final ' + types[i] + ' ' + name + ';');
    const ctor = named.map(({ name }, i) => '    ' + (types[i]!.endsWith('?') ? '' : 'required ') + 'this.' + name + ',');
    let body = 'class ' + safeName + ' {\n' + lines.join('\n') + '\n\n  const ' + safeName + '({\n' + ctor.join('\n') + '\n  });';
    const key = (k: string) => JSON.stringify(k).replaceAll('$', '\\$');
    if (options.methods) {
      const read = named.map(({ name, f }, i) => {
        const t = types[i]!,
          raw = 'json[' + key(f.name) + ']',
          model = models.get(f.name),
          element = items.get(f.name);
        const one = (v: string, type: string) =>
          model
            ? model.name + '.fromJson(' + v + ' as Map<String, dynamic>)'
            : type.startsWith('double')
              ? '(' + v + ' as num).toDouble()'
              : v + ' as ' + type;
        const convert =
          model?.array || element
            ? '(' +
              raw +
              ' as List).map((v) => ' +
              (model?.nullableItem || element?.empty ? 'v == null ? null : ' : '') +
              one('v', element ? dartType(element) : '') +
              ').toList()'
            : one(raw, t);
        return '    ' + name + ': ' + (t.endsWith('?') ? raw + ' == null ? null : ' : '') + convert + ',';
      });
      const write = named.map(({ name, f }, i) => {
        const m = models.get(f.name);
        const suffix = !m ? '' : m.array ? '.map((v) => v' + (m.nullableItem ? '?' : '') + '.toJson()).toList()' : '.toJson()';
        return '    ' + key(f.name) + ': ' + name + (suffix && types[i]!.endsWith('?') ? '?' : '') + suffix + ',';
      });
      body +=
        '\n\n  factory ' +
        safeName +
        '.fromJson(Map<String, dynamic> json) => ' +
        safeName +
        '(\n' +
        read.join('\n') +
        '\n  );\n\n  Map<String, dynamic> toJson() => {\n' +
        write.join('\n') +
        '\n  };';
    }
    if (options.copyWith)
      body +=
        '\n\n  ' +
        safeName +
        ' copyWith({' +
        named.map(({ name }, i) => types[i]!.replace(/\?$/, '') + '? ' + name).join(', ') +
        '}) => ' +
        safeName +
        '(\n' +
        named.map(({ name }) => '    ' + name + ': ' + name + ' ?? this.' + name + ',').join('\n') +
        '\n  );';
    return append(body + '\n}');
  }
  if (target === 'php') {
    if (options.namespace && !options.namespace.split('\\').every((s) => /^[a-zA-Z_]\w*$/.test(s)))
      return refuse('Use a valid PHP namespace.');
    const used = new Set<string>();
    const props = fields.map((f) => ({ f, name: identifier(casing(f.name), /[^A-Za-z0-9_]/g, PHP_RESERVED, used) }));
    const key = (s: string) => "'" + s.replaceAll('\\', '\\\\').replaceAll("'", "\\'") + "'";
    if (fields.some((f) => /\0|\p{Cs}/u.test(f.name))) return refuse('PHP property keys cannot contain a null byte here.');
    const args = props.map(({ name, f }) => {
      const child = models.get(f.name);
      const type = child && !child.array ? (f.empty || f.missing ? '?' : '') + child.name : phpType(f);
      const item = child?.array
        ? '    /** @var ' +
          (child.nullableItem ? '(' + child.name + '|null)' : child.name) +
          '[]' +
          (f.empty || f.missing ? '|null' : '') +
          ' */\n'
        : '';
      return note(f.name, name) + item + '    public ' + type + ' $' + name + ',';
    });
    let body =
      (depth ? '' : '<?php\n' + (options.namespace ? 'namespace ' + options.namespace + ';\n\n' : '')) +
      'final class ' +
      safeName +
      '\n{\n  public function __construct(\n' +
      args.join('\n') +
      '\n  ) {}';
    if (options.methods) {
      const convert = (f: RecordField, raw: string, read: boolean) => {
        const child = models.get(f.name);
        if (!child) return raw + (read && f.missing ? ' ?? null' : '');
        const one = (value: string) => (read ? child.name + '::fromArray(' + value + ')' : value + '->toArray()');
        const expression = child.array
          ? 'array_map(fn($v) => ' + (child.nullableItem ? '$v === null ? null : ' : '') + one('$v') + ', ' + raw + ')'
          : one(raw);
        return f.empty || f.missing ? 'isset(' + raw + ') ? ' + expression + ' : null' : expression;
      };
      body +=
        '\n\n  public static function fromArray(array $data): self\n  {\n    return new self(\n' +
        props.map(({ f }) => '      ' + convert(f, '$data[' + key(f.name) + ']', true) + ',').join('\n') +
        '\n    );\n  }\n\n  public function toArray(): array\n  {\n    return [\n' +
        props.map(({ f, name }) => '      ' + key(f.name) + ' => ' + convert(f, '$this->' + name, false) + ',').join('\n') +
        '\n    ];\n  }';
    }
    return append(body + '\n}');
  }
  const quote = options.dialect === 'MySQL' ? '\x60' : '"';
  const sqlName = (s: string) => quote + s.replaceAll(quote, quote + quote) + quote;
  // SQL INSERT, with the quoting of the SQL standard.
  if (fields.some((f) => !f.name || f.name.includes('\0'))) return refuse('A field name can’t be used as an SQL column.');
  if (typeName.includes('\0')) return refuse('An SQL table name cannot contain a null character.');
  if (options.dialect !== 'PostgreSQL' && new Set(fields.map((f) => f.name.toLowerCase())).size < fields.length)
    return refuse(`Two fields differ only in upper and lower case. ${options.dialect} cannot hold both.`);
  // Keep the existing lowercase convention for ordinary names. Preserve quoted identifiers verbatim.
  const table = sqlName(/^[A-Za-z_][A-Za-z0-9_]*$/.test(typeName) ? typeName.toLowerCase() : typeName || 'recorditem');
  const columns = fields.map((f) => sqlName(f.name)).join(', ');
  const statements: string[] = [];
  const numeric = (f: RecordField) => f.kinds.size > 0 && [...f.kinds].every((k) => k === 'int' || k === 'float');
  const texts = fields.map((f) => options.dialect === 'MySQL' && numeric(f) && sqlNumeric(f, 'MySQL') === 'TEXT');
  if ((columns.length + table.length + 28) * records.length > 8000000) return refuse('These SQL statements are too large.');
  if (options.sql !== 'Insert') {
    if (options.primary && !names.has(options.primary)) return refuse('Choose an existing primary key.');
    const definitions = fields.map((f) => {
      const all = [...f.kinds];
      const type = numeric(f)
        ? f.kinds.has('float') || f.long
          ? sqlNumeric(f, options.dialect)
          : 'BIGINT'
        : all.length === 1 && all[0] === 'bool'
          ? 'BOOLEAN'
          : 'TEXT';
      return '  ' + sqlName(f.name) + ' ' + type + (f.name === options.primary ? ' PRIMARY KEY' : '');
    });
    statements.push('CREATE TABLE ' + table + ' (\n' + definitions.join(',\n') + '\n);');
  }
  if (options.sql !== 'Create')
    for (const record of records) {
      const values = fields.map((f, i) => sqlValue(record.get(f.name), options.dialect, texts[i]));
      if (values.some((v) => v.includes('\0'))) return refuse('A value holds a null character, which SQL text can’t carry.');
      statements.push(`INSERT INTO ${table} (${columns}) VALUES (${values.join(', ')});`);
    }
  if (options.dialect === 'MySQL' && statements.some((s) => s.includes('\\')))
    return refuse('Backslashes depend on MySQL settings. Use a different dialect or remove them.');
  // MySQL reads a backslash inside quotes as the start of an escape unless it is told not to.
  if (statements.some((line) => line.includes('\\'))) {
    statements.unshift('-- Holds backslashes. In MySQL, turn on NO_BACKSLASH_ESCAPES and ANSI_QUOTES first.');
  }
  return done(statements.join('\n'));
}
