import { mount } from '@vue/test-utils';
import { expect, it, vi } from 'vitest';
import JsonStudio from '@/components/studio/JsonStudio.vue';
import * as clipboard from '@/lib/clipboard';
import { defaults, parse, type Options } from '@/lib/studio/document';
import { processDocument } from '@/lib/studio/engine';

const convert = (source: string, to: string, options: Partial<Options> = {}) =>
  processDocument({ source, secondary: '', mode: 'Convert', options: { ...defaults, to, ...options } });
const fields = [
  { from: '/person/a~1b~0', name: 'id' },
  { from: '/values/0', name: '__proto__' },
];
const recipe = JSON.stringify({ records: '$.groups[*].orders', fields });

it('reuses only a record path and field mappings, preserving exact tokens, nulls and nested lists', () => {
  for (const id of ['-0', '1.00e400', '9007199254740993']) {
    const source = `{"groups":[{"orders":[{"person":{"a/b~":${id}},"values":[null],"private":"omit"}]},{"orders":[]}]}`;
    const result = convert(source, 'transform', { recipe });
    expect(result.error).toBe('');
    expect(parse(result.output).tokens).toEqual(parse(`[{"id":${id},"__proto__":null}]`).tokens);
    expect(result.nativeConversion).toBe(false);
  }
});

it('rejects invalid or ambiguous recipes, missing fields and excessive expansion without partial output', () => {
  const source = '[{"id":0},{"id":1}]';
  const id = { from: '/id', name: 'n' };
  for (const [records, fields] of [
    ['$[?(@.id.constructor())]', [id]],
    ['$.absent', [id]],
    ['$', [id, id]],
    ['$', [{ ...id, from: '/constructor' }]],
    ['$', [{ ...id, from: '/bad~' }]],
    ['$', [{ ...id, op: 'script' }]],
    ['$', Array.from({ length: 33 }, (_, i) => ({ ...id, name: String(i) }))],
  ]) {
    const r = convert(source, 'transform', { recipe: JSON.stringify({ records, fields }) });
    expect(r.error).not.toBe('');
    expect(r.output).toBe('');
    expect(r.nativeConversion).toBe(false);
  }
  const large = JSON.stringify([{ id: '🙂'.repeat(300000) }]);
  const copy = JSON.stringify({ records: '$', fields: [id, { ...id, name: 'other' }] });
  expect(convert(large, 'transform', { recipe: copy }).error).toContain('2 MiB');
  expect(convert('[{"id":0},{}]', 'transform', { recipe: copy }).error).toMatch(/record 2/i);
  expect(convert(source, 'transform', { recipe: '{"records":"$","records":"$","fields":[]}' }).error).toMatch(/unique/i);
});

const orders =
  '{"orders":[{"id":9007199254740993,"items":[{"line":{"qty":-0,"tags":["a","b"]}},{"line":{"qty":1.00e400,"tags":[null]}}]},{"id":2,"items":[]}]}';
const steps = [
  { op: 'expand', from: '/items' },
  { op: 'unpack', from: '/items/line' },
  { op: 'expand', from: '/items/tags' },
];
const reshape = (source: string, steps: unknown, fields: { from: string; name: string }[] = []) =>
  convert(source, 'transform', { recipe: JSON.stringify({ records: '$.orders', steps, fields }) });

it('expands nested lists in order, carries parent IDs and projects fields from the last step', () => {
  const result = reshape(orders, steps, [
    { from: '/id', name: 'order' },
    { from: '/items/qty', name: 'qty' },
    { from: '/items/tags', name: 'tag' },
  ]);
  expect(result.error).toBe('');
  expect(result.recipePreview).toMatchObject({ counts: [2, 2, 2, 3], skipped: 1 });
  expect(parse(result.output).tokens).toEqual(
    parse(
      '[{"order":9007199254740993,"qty":-0,"tag":"a"},{"order":9007199254740993,"qty":-0,"tag":"b"},{"order":9007199254740993,"qty":1.00e400,"tag":null}]',
    ).tokens,
  );
});

it('removes only the selected keys and treats escaped and prototype names as data', () => {
  const result = reshape('{"orders":[{"x":1,"a/b":{"__proto__":"\\u0061"},"last":2,"only":{"x":3}}]}', [
    { op: 'remove', from: '/x' },
    { op: 'unpack', from: '/a~1b' },
    { op: 'remove', from: '/last' },
    { op: 'remove', from: '/only/x' },
  ]);
  expect(result.error).toBe('');
  expect(parse(result.output).tokens).toEqual(parse('[{"__proto__":"\\u0061","only":{}}]').tokens);
});

it('stops at a conflicting or missing step and rejects unsafe recipes and oversized intermediate rows', () => {
  for (const [source, operations, message] of [
    ['{"orders":[{"a":{"id":1},"\\u0069d":2}]}', [{ op: 'unpack', from: '/a' }], /step 1.*(collision|repeated|same name)/i],
    ['{"orders":[{"items":[{"line":{}},{}]}]}', steps, /step 2.*record 2.*missing/i],
    ['{"orders":[{"items":[]}]}', steps, /step 1.*empty/i],
    [orders, [steps[1]], /step 1.*missing/i],
    [orders, [{ op: 'expand', from: '/id' }], /step 1.*list/i],
    [orders, [{ op: 'remove', from: '/items/0' }], /step 1.*object/i],
    [orders, [{ op: 'script', from: '/id' }], /step 1/i],
    [orders, [{ ...steps[0], value: 'secret' }], /step 1/i],
    [orders, [null], /step 1/i],
    [orders, [{ op: 'expand', from: '/bad~' }], /step 1/i],
    [orders, Array(9).fill(steps[0]), /8 steps/i],
    [JSON.stringify({ orders: [{ id: '🙂'.repeat(100000), items: Array(6).fill(0) }] }), [steps[0]], /2 MiB/],
    [JSON.stringify({ orders: [{ id: Array(400).fill(1), items: Array(300).fill(0) }] }), [steps[0]], /100,000/],
  ] as const) {
    const result = reshape(source, operations, [{ from: '/items', name: 'item' }]);
    expect(result.error).toMatch(message);
    expect(result.output).toBe('');
    expect(result.nativeConversion).toBe(false);
  }
});

const schema = JSON.stringify({
  type: 'array',
  items: { $ref: '#/$defs/order' },
  $defs: {
    order: {
      type: 'object',
      required: ['id', 'name', 'email', 'date', 'paid', 'value'],
      properties: {
        id: { type: 'integer' },
        name: { type: 'string' },
        email: { type: 'string' },
        date: { type: 'string' },
        paid: { type: 'boolean' },
        value: { type: 'number' },
      },
      additionalProperties: false,
    },
  },
});

it('generates repeatable, typed, schema-valid samples through local references', () => {
  const sample = (seed: number) => convert(schema, 'samples', { seed, sampleCount: 4 });
  const first = sample(0);
  expect(first.error).toBe('');
  expect(first.output).not.toBe('');
  expect(first.output).toBe(sample(0).output);
  expect(first.output).not.toBe(sample(1).output);
  const rows = JSON.parse(first.output);
  expect(rows).toHaveLength(4);
  expect(rows[0].email).toMatch(/@example\.test$/);
  expect(rows[0].date).toMatch(/^\d{4}-\d\d-\d\d$/);
  expect(rows[0].name).toMatch(/\w+ \w+/);
  expect(processDocument({ source: first.output, secondary: '', mode: 'Format', options: { ...defaults, schema } }).error).toBe(
    '',
  );
});

it('uses template shape, never original values, and keeps prototype names inert', () => {
  const source = '{"__proto__":{"email":"secret@invalid"},"notes":["private"],"paid":true}';
  const made = convert(source, 'samples', { sampleTemplate: true, sampleCount: 3 });
  expect(made.error).toBe('');
  expect(made.output).not.toMatch(/private|secret/);
  const data = JSON.parse(made.output);
  expect(data).toHaveLength(3);
  expect(data[0].__proto__.email).toMatch(/@example\.test$/);
  expect(typeof data[0].notes[0]).toBe('string');
});

it('refuses impossible, unbounded and external sample rules before publishing any result', () => {
  for (const rule of [
    'false',
    '{"type":"object","required":["x"],"additionalProperties":false}',
    '{"type":"object","properties":{"loop":{"$ref":"#"}}}',
    '{"type":"string","$ref":"#/$defs/n","$defs":{"n":{"type":"number"}}}',
    '{"$ref":"https://example.test/schema"}',
    '{"pattern":"unavailable"}',
    '{"type":"array","items":false}',
    '{"type":"array","items":'.repeat(18) + 'true' + '}'.repeat(18),
  ]) {
    const result = convert(rule, 'samples');
    expect(result.error, rule).not.toBe('');
    expect(result.nativeConversion).toBe(false);
    expect(result.output).toBe('');
  }
  for (const opts of [{ sampleCount: 0 }, { sampleCount: 1001 }, { sampleCount: 2.2 }, { seed: -1 }, { seed: 2 ** 32 }])
    expect(convert(schema, 'samples', opts).error).not.toBe('');
  const wide = JSON.stringify({ properties: Object.fromEntries(Array.from({ length: 25 }, (_, i) => [i, true])) });
  expect(convert(wide, 'samples', { sampleCount: 1000 }).error).toContain('25,000');
  const long = JSON.stringify({ properties: { ['a'.repeat(3000)]: true } });
  expect(convert(long, 'samples', { sampleCount: 1000 }).error).toContain('2 MiB');
});

it('builds and reopens a recipe without copying values or trusting unknown steps', async () => {
  const copy = vi.spyOn(clipboard, 'copyText').mockResolvedValue(true);
  const w = mount(JsonStudio, { props: { initial: 'structured' } });
  try {
    const source = '{"orders":[{"person":{"name":"private"},"memo":"omit"}]}';
    const input = w.get<HTMLTextAreaElement>('#u01-input');
    const click = (text: string) =>
      w
        .findAll('button')
        .find((b) => b.text() === text)!
        .trigger('click');
    await input.setValue(source);
    await click('Convert');
    await w.get('[aria-label="Other format"]').setValue('transform');
    const lists = w.get('[aria-label="Choose a record list"]');
    await vi.waitFor(() => expect(lists.text()).toContain('orders'));
    await lists.setValue('$["orders"]');
    const choices = w.get('[aria-label="Add from first record"]');
    await vi.waitFor(() => expect(choices.text()).toContain('/person/name'));
    await choices.setValue('/person/name');
    await click('Copy recipe');
    const saved = copy.mock.calls[0]![0];
    expect(JSON.parse(saved)).toEqual({ records: '$["orders"]', fields: [{ from: '/person/name', name: 'name' }] });
    await click('Remove');
    await click('Paste recipe…');
    const paste = w.get('[aria-label="Recipe JSON"]');
    await paste.setValue('{"records":"$","fields":[],"script":"not a step"}');
    await click('Load recipe');
    expect(w.get('[role="dialog"] [role="alert"]').text()).toMatch(/recipe/i);
    await paste.setValue(saved);
    await click('Load recipe');
    await vi.waitFor(() =>
      expect(JSON.parse(w.get<HTMLTextAreaElement>('#studio-result').element.value)).toEqual([{ name: 'private' }]),
    );
    expect(input.element.value).toBe(source);
  } finally {
    w.unmount();
    copy.mockRestore();
  }
});

it('builds, reorders and reuses nested steps without changing the source or copying record values', async () => {
  let complete!: (ok: boolean) => void;
  const copy = vi.spyOn(clipboard, 'copyText').mockImplementation(
    () =>
      new Promise<boolean>((resolve) => {
        complete = resolve;
      }),
  );
  const w = mount(JsonStudio, { props: { initial: 'structured' } });
  try {
    const input = w.get<HTMLTextAreaElement>('#u01-input');
    const click = (text: string) =>
      w
        .findAll('button')
        .find((button) => button.text() === text)!
        .trigger('click');
    await input.setValue(orders);
    await click('Convert');
    await w.get('[aria-label="Other format"]').setValue('transform');
    await w.get('[aria-label="Record path"]').setValue('$.orders');
    const add = w.get('[aria-label="Add step"]');
    for (const step of steps) {
      await vi.waitFor(() => expect(add.find(`option[value="${step.from}"]`).exists()).toBe(true));
      await add.setValue(step.from);
    }
    await vi.waitFor(() => expect(w.text()).toContain('1 empty list skipped'));
    await w.get('[aria-label="Add from first record"]').setValue('/items/qty');
    await click('Copy recipe');
    const saved = copy.mock.calls[0]![0];
    expect(JSON.parse(saved)).toEqual({ records: '$.orders', steps, fields: [{ from: '/items/qty', name: 'qty' }] });
    const result = () => w.get<HTMLTextAreaElement>('#studio-result').element.value;
    await vi.waitFor(() => expect(parse(result()).tokens).toEqual(parse('[{"qty":-0},{"qty":-0},{"qty":1.00e400}]').tokens));
    await click('Hide recipe');
    expect(w.find('[aria-label="Transform recipe"]').exists()).toBe(false);
    expect(result()).toContain('1.00e400');
    await click('Show recipe');
    await w.get('[aria-label="Move step 2 up"]').trigger('click');
    complete(true);
    expect(w.find('#studio-result').exists()).toBe(false);
    await vi.waitFor(() => expect(w.get('[role="alert"]').text()).toMatch(/step 1.*missing/i));
    expect(w.get('[data-testid="devtools-status"]').text()).toContain('1 error');
    expect(input.element.value).toBe(orders);
    await w.get('[aria-label="Remove step 1"]').trigger('click');
    await input.setValue(orders.replace('1.00e400', '9007199254740995'));
    await click('Paste recipe…');
    await w.get('[aria-label="Recipe JSON"]').setValue(saved);
    await click('Load recipe');
    await vi.waitFor(() => expect(result()).toContain('9007199254740995'));
    const output = result();
    await w.get('[aria-label="Use as input"]').trigger('click');
    expect(input.element.value).toBe(output);
    await w.get('[aria-label="Undo"]').trigger('click');
    expect(input.element.value).toBe(orders.replace('1.00e400', '9007199254740995'));
  } finally {
    w.unmount();
    copy.mockRestore();
  }
});

it('previews in Convert, clears stale output and only replaces the source on request', async () => {
  const w = mount(JsonStudio, { props: { initial: 'structured' } });
  try {
    const input = w.get<HTMLTextAreaElement>('#u01-input');
    const source = '{"orders":[{"amount":1e400,"memo":"private"}]}';
    await input.setValue(source);
    await w.get('[role="tab"][aria-label="Convert"]').trigger('click');
    const format = w.get('[aria-label="Other format"]');
    await format.setValue('transform');
    await w.get('[aria-label="Record path"]').setValue('$.orders');
    const click = (text: string) =>
      w
        .findAll('button')
        .find((b) => b.text() === text)!
        .trigger('click');
    await click('Add field');
    await w.get('[aria-label="Field path 1"]').setValue('/amount');
    const name = w.get('[aria-label="Output name 1"]');
    await name.setValue('orderTotal');
    const result = () => w.get<HTMLTextAreaElement>('#studio-result').element.value;
    await vi.waitFor(() => expect(result()).toContain('1e400'));
    expect(result()).not.toContain('private');
    expect(input.element.value).toBe(source);
    await name.setValue('');
    expect(w.get('[data-testid="save-output-btn"]').attributes('disabled')).toBeDefined();
    await vi.waitFor(() => expect(w.get('[role="alert"]').text()).toMatch(/name/i));
    await format.setValue('samples');
    await input.setValue(schema);
    await w.get('[aria-label="Sample count"]').setValue(3);
    await w.get('[aria-label="Sample seed"]').setValue(42);
    await vi.waitFor(() => expect(JSON.parse(result())).toHaveLength(3));
    expect(input.element.value).toBe(schema);
    const generated = result();
    await w.get('[aria-label="Use as input"]').trigger('click');
    expect(input.element.value).toBe(generated);
    await w.get('[aria-label="Undo"]').trigger('click');
    expect(input.element.value).toBe(schema);
  } finally {
    w.unmount();
  }
});
