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

it('prevents untyped values from silently rounding large IDs in mixed lists and unexpanded objects', () => {
  for (const target of ['Rust', 'Go', 'Kotlin']) {
    const id = target === 'Rust' ? '1234567890123456789012345' : '9007199254740993';
    expect(sample(target, `{"ids":[${id},"sample"]}`).error, target).toContain('integer');
    expect(sample(target, `{"data":{"ids":[${id}]}}`, false).error, target).toContain('integer');
    expect(sample(target, '{"ids":[9007199254740991,"sample"]}').error, target).toBe('');
  }
  expect(sample('Rust', '{"ids":[9223372036854775807,"sample"]}').error).toBe('');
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
