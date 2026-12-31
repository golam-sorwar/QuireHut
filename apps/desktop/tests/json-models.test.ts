import { expect, it } from 'vitest';
import { defaults } from '@/lib/studio/document';
import { processDocument } from '@/lib/studio/engine';

function sample(target: string, source: string, nested = true, name = defaults.name) {
  return processDocument({
    mode: 'Generate Code',
    source,
    secondary: '',
    options: { ...defaults, target, nested, name, methods: true },
  });
}

it('rejects model names that cannot declare a Python class or shadow Swift’s CodingKey protocol', () => {
  for (const name of ['None', 'True', 'False']) expect(sample('Python', '{"x":1}', true, name).error).toContain('model name');
  expect(sample('Swift', '{"x":1}', true, 'CodingKey').error).toContain('model name');
});

it('keeps reserved nested keys distinct from the fields that already use their safe names', () => {
  for (const [target, word, declaration] of [
    ['Rust', 'match', 'pub field_match: i64'],
    ['Rust', 'gen', 'pub field_gen: i64'],
    ['Java', 'synchronized', 'Long field_synchronized;'],
    ['Kotlin', 'fun', 'val field_fun: Long'],
    ['Kotlin', 'when', 'val field_when: Long'],
    ['Swift', 'guard', 'let field_guard: Int64'],
  ] as const) {
    const r = sample(target, `{"rows":[{"${word}":9007199254740993,"field_${word}":true}]}`);
    expect(r.output, target).toContain(`"${word}"`);
    expect(r.output, target).toContain(declaration);
    expect(r.output, target).toContain(`field_${word}_1`);
  }
});

it('checks both signed 64-bit endpoints by value, including fields missing from another record', () => {
  const input = '[{"id":-9223372036854775808},{"id":9223372036854775807},{}]';
  for (const [target, type] of Object.entries({
    Go: 'Id *int64',
    Rust: 'id: Option<i64>',
    Python: 'id: int | None',
    Java: 'Long id;',
    Kotlin: 'id: Long?',
    Swift: 'id: Int64?',
    'C#': 'long? Id',
    Dart: 'int? id;',
    PHP: '?int $id',
    TypeScript: 'id?: bigint;',
  })) {
    const result = sample(target, input);
    expect(result.output, target + ': ' + result.error).toContain(type);
  }
  expect(sample('TypeScript', '{"id":9007199254740991}').output).toContain('id: number');
  expect(sample('TypeScript', '{"id":9007199254740992}').issues.join(' ')).toContain('bigint');
});

it('never widens an out-of-range integer to floating point', () => {
  const input = '{"id":-9223372036854775809}';
  expect(sample('Python', input).output).toContain('id: int');
  expect(sample('Java', input).output).toContain('java.math.BigInteger id');
  for (const target of ['Go', 'Swift', 'C#', 'Kotlin', 'Rust', 'PHP', 'Dart']) {
    const r = sample(target, input);
    expect(r.output, target).toBe('');
    expect(r.error, target).toMatch(/integer|64-bit/i);
  }
  expect(sample('Rust', '[{"m":9007199254740993},{"m":1.5}]').error).toContain('integer');
});

it('keeps untyped large IDs as written in mixed lists and unexpanded objects', () => {
  for (const [target, exact] of [
    ['Rust', 'Box<serde_json::value::RawValue>'],
    ['Go', 'json.RawMessage'],
    ['Kotlin', 'com.google.gson.JsonElement'],
  ] as const) {
    const id = target === 'Rust' ? '1234567890123456789012345' : '9007199254740993';
    expect(sample(target, `{"ids":[${id},"sample"]}`).output, target).toContain(exact);
    expect(sample(target, `{"data":{"ids":[${id}]}}`, false).output, target).toContain(exact);
    expect(sample(target, '{"ids":[9007199254740991,"sample"]}').output, target).not.toContain(exact);
  }
  expect(sample('Rust', '{"ids":[9223372036854775807,"sample"]}').output).not.toContain('RawValue');
  const swift = sample('Swift', '{"ids":[1234567890123456789012345,"sample"]}');
  expect(swift.output).toContain('let ids: [JSONValue]');
  expect(swift.output).toContain('case number(Decimal)');
  expect(sample('Swift', `{"ids":[${'9'.repeat(39)},"sample"]}`).error).toContain('38 digits');
});

it('writes long integers so that SQLite and MySQL keep every digit', () => {
  const made = (dialect: string, source: string) =>
    processDocument({
      mode: 'Generate Code',
      source,
      secondary: '',
      options: { ...defaults, target: 'SQL INSERT', sql: 'Both', dialect },
    });
  const sql = (dialect: string) => made(dialect, '[{"id":1234567890123456789012345,"n":1.5},{"id":5,"n":2}]').output;
  expect(made('SQLite', '{"id":1,"ID":2}').error).toContain('upper and lower case');
  expect(made('PostgreSQL', '{"id":1,"ID":2}').error).toBe('');
  expect(sql('SQLite')).toMatch(/"id" TEXT[\s\S]*VALUES \('1234567890123456789012345', 1\.5\)/);
  expect(sql('MySQL')).toMatch(/\x60id\x60 DECIMAL\(65, 0\),\s+\x60n\x60 DOUBLE/);
  expect(made('MySQL', '[{"id":9007199254740993},{"id":1.5}]').output).toContain('`id` DECIMAL(65, 30)');
  // MySQL holds 65 digits, of which 30 can come after the point. Above that the digits are kept as text.
  const long = '1'.repeat(70);
  expect(made('MySQL', `{"id":${long}}`).output).toMatch(new RegExp(`\x60id\x60 TEXT[\\s\\S]*VALUES \\('${long}'\\)`));
  const forty = '2'.repeat(40);
  expect(made('MySQL', `[{"id":${forty}},{"id":1.5}]`).output).toMatch(
    new RegExp(`\x60id\x60 DECIMAL\\(65, 25\\)[\\s\\S]*VALUES \\(${forty}\\)`),
  );
  const deep = '0.' + '3'.repeat(28);
  expect(made('MySQL', `[{"id":${forty}},{"id":${deep}},{"id":2e-3}]`).output).toMatch(
    new RegExp(`\x60id\x60 TEXT[\\s\\S]*\\('${deep}'\\)[\\s\\S]*\\('2e-3'\\)`),
  );
  expect(sql('PostgreSQL')).toMatch(/"id" NUMERIC[\s\S]*VALUES \(1234567890123456789012345, 1\.5\)/);
});

it('gives Kotlin fields that differ only in their first letter, and class members, names of their own', () => {
  const kotlin = sample('Kotlin', '{"name":1,"Name":2,"Class":3}').output;
  expect(kotlin).toContain('val Name_1: Long');
  expect(kotlin).toContain('val Class_2: Long');
  expect(sample('C#', '{"ToString":1}').output).toContain('long Field_ToString');
  const wide = (n: number) => '{' + Array.from({ length: n }, (_, i) => `"f${i}":1`).join(',') + '}';
  expect(sample('Kotlin', wide(120)).error).toBe('');
  expect(sample('Kotlin', wide(130)).error).toContain('Kotlin');
});

it('distinguishes null items from a missing list and keeps exact integer element types', () => {
  const input = '[{"ids":[9007199254740993,null],"rows":[null,{"n":2}]},{}]';
  const ts = sample('TypeScript', input).output;
  expect(ts).toContain('ids?: (bigint | null)[]');
  expect(ts).toContain('rows?: (InvoiceRecord_2_rows | null)[]');
  const dart = sample('Dart', input).output;
  expect(dart).toContain('List<int?>? ids');
  expect(dart).toContain('v == null ? null : InvoiceRecord_2_rows.fromJson');
  expect(dart).toContain('rows?.map((v) => v?.toJson())');
  expect(sample('PHP', input).output).toContain('$v === null ? null : InvoiceRecord_2_rows::fromArray');
  for (const target of ['PHP', 'Dart']) expect(sample(target, '{"ids":[9223372036854775808]}').error).toContain('64-bit');
});

it('merges nested records across rows, preserving nullability, array element types and original keys', () => {
  const input = '[{"parts":[{"item-id":9007199254740993}]},{"parts":[{"ready":false}]}]';
  for (const [target, type] of Object.entries({
    Go: '[]InvoiceRecord_1_parts',
    Rust: 'Vec<InvoiceRecord_1_parts>',
    Python: 'list[InvoiceRecord_1_parts]',
    Java: 'InvoiceRecord_1_parts[]',
    Kotlin: 'List<InvoiceRecord_1_parts>',
    Swift: '[InvoiceRecord_1_parts]',
    'C#': 'InvoiceRecord_1_parts[]',
    PHP: 'InvoiceRecord_1_parts::fromArray',
    Dart: 'List<InvoiceRecord_1_parts>',
    TypeScript: 'InvoiceRecord_1_parts[]',
  })) {
    const r = sample(target, input);
    expect(r.output, target + ': ' + r.error).toContain(type);
    expect(r.output, target).toContain('item-id');
    expect(r.output, target).toMatch(/ready/i);
    expect(sample(target, input, false).output, target).not.toContain('InvoiceRecord_1_parts');
  }
  expect(sample('Swift', input).output).toContain('item_id: Int64?');
  expect(sample('Rust', '{"a":[1,null]}').output).toContain('Vec<Option<i64>>');
  expect(sample('Java', input).output).toContain('public static class InvoiceRecord_1_parts');
  const php = sample('PHP', '{"a":null,"b":{"n":1}}').output;
  expect(php.match(/<\?php/g)).toHaveLength(1);
  expect(php).toContain('$this->b->toArray()');
});
