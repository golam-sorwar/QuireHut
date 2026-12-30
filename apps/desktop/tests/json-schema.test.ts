import { mount } from '@vue/test-utils';
import { expect, it, vi } from 'vitest';
import JsonStudio from '@/components/studio/JsonStudio.vue';
import { defaults, indexDocument, parse } from '@/lib/studio/document';
import { processDocument } from '@/lib/studio/engine';
import { schemaSuggestions, schemaVerdict, validateSchema } from '@/lib/studio/schema';

const run = (source: string, schema: string) =>
  processDocument({ source, mode: 'Format', secondary: '', options: { ...defaults, schema } });
const schema = JSON.stringify({
  $schema: 'https://json-schema.org/draft/2020-12/schema',
  type: 'array',
  items: { $ref: '#/$defs/line', additionalProperties: false, properties: { qty: true } },
  $defs: {
    line: { type: 'object', required: ['qty'], properties: { qty: { $ref: '#/$defs/a~1b~0%20count' } } },
    'a/b~ count': { type: 'integer' },
  },
});

it('resolves escaped pointers, applies siblings and offers offline hints at exact source offsets', () => {
  const good = '[{"qty":9223372036854775807},{"qty":1.00e400}]';
  const r = run(good, schema);
  expect(r.error).toBe('');
  expect(parse(r.output).tokens).toEqual(parse(good).tokens);
  const source = '[\r\n {"qty":1.2}, {}, {"qty":1,"extra":3}]';
  const bad = run(source, schema);
  expect(bad.output).toBe('');
  expect(bad.issues).toHaveLength(3);
  expect(bad.issues[0]).toContain('$[0]["qty"]');
  expect(bad.issues[1]).toMatch(/qty.*integer/);
  expect(bad.issues[2]).toContain('extra');
  expect(bad.locations).toEqual([source.indexOf('1.2'), source.indexOf('{}') + 1, source.indexOf('"extra"')]);
});

it('resolves only real schema nodes and does not inherit JavaScript properties', () => {
  const s =
    '{"properties":{"__proto__":{"type":"integer"},"x":{"$ref":"#/properties/__proto__"}},"additionalProperties":{"type":"string"}}';
  expect(run('{"__proto__":1,"x":2,"other":"yes"}', s).error).toBe('');
  expect(run('{"__proto__":false,"x":1.9,"other":0}', s).issues).toHaveLength(3);
  expect(run('1', '{"$defs":{"":false},"$ref":"#/$defs/"}').issues).toHaveLength(1);
  expect(run('1', 'true').error).toBe('');
  expect(run('{"x":1,"x":1}', '{}').error).toMatch(/repeated|unique/i);
});

it('rejects external, broken, circular and unsupported rules even in unvisited definitions', () => {
  const fetch = vi.spyOn(globalThis, 'fetch').mockRejectedValue(Error('Unexpected request'));
  try {
    for (const ref of [
      'https://example.test/a',
      'file:///a',
      'other.json#/$defs/i',
      '#bad',
      '#/%xx',
      '#/$defs/~2',
      '#/$defs/constructor',
      '#/properties',
      '#/title',
    ]) {
      const input = JSON.stringify({ title: 'not a schema', properties: {}, $defs: { unused: { $ref: ref } } });
      expect(run('{}', input).error, ref).toMatch(/Schema.*(reference|pointer|\$ref)/i);
    }
    expect(run('{}', '{"$ref":"#"}').error).toMatch(/cycl/i);
    expect(run('{}', '{"$defs":{"a":{"$ref":"#/$defs/b"},"b":{"$ref":"#/$defs/a"}}}').error).toMatch(/cycl/i);
    expect(run('{}', '{"$defs":{"unused":{"pattern":"a"}}}').error).toContain('Unsupported keyword pattern');
    expect(fetch).not.toHaveBeenCalled();
  } finally {
    fetch.mockRestore();
  }
});

it('bounds recursive descent and reports the issue cap without changing the shared API profile', () => {
  const recursive = '{"type":"object","properties":{"child":{"$ref":"#"}}}';
  expect(run('{"child":{"child":1}}', recursive).issues[0]).toContain('$["child"]["child"]');
  expect(run('{"child":'.repeat(32) + '{}' + '}'.repeat(32), recursive).error).toBe('');
  expect(run('{"child":'.repeat(33) + '{}' + '}'.repeat(33), recursive).error).toMatch(/too many.*reference/i);
  const fanout = '{"$defs":{"a":{"items":{"$ref":"#"}}},"$ref":"#/$defs/a","items":{"$ref":"#"}}';
  expect(run('['.repeat(14) + '1,2,3,4,5,6' + ']'.repeat(14), fanout).error).toMatch(/too many checks/i);
  const bad = run('[' + '1,'.repeat(50) + '1]', '{"items":false}');
  expect(bad.issues).toHaveLength(50);
  expect(bad.locations).toHaveLength(50);
  expect(bad.error).toContain('50');
  for (const text of [schema, 'true', '{"items":false}', '{"additionalProperties":{}}'])
    expect(() => validateSchema(parse('[]').root, text)).toThrow();
  expect(validateSchema(parse('1.00').root, '{"type":"integer"}')).toEqual([]);
});

it('jumps to the input problem or to the schema itself and confirms when both match', async () => {
  const w = mount(JsonStudio, { props: { initial: 'structured' }, attachTo: document.body });
  try {
    const input = w.get<HTMLTextAreaElement>('#u01-input');
    await input.setValue('[{"qty":false}]');
    const toggle = () => w.get('[aria-controls="json-studio-options"]').trigger('click');
    const field = () => w.get<HTMLTextAreaElement>('[aria-label="Local JSON Schema"]');
    await toggle();
    await field().setValue(schema);
    await toggle();
    await w.get('.bar.warning button').trigger('click');
    expect(input.element.selectionStart).toBe(input.element.value.indexOf('false'));
    await input.setValue('[{"qty":1}]');
    expect(w.get('[data-testid="devtools-status"]').text()).toContain('Matches local schema');
    await toggle();
    await field().setValue('{\n"oops":}');
    await toggle();
    await w.get('[role="alert"] button').trigger('click');
    expect(document.activeElement).toBe(field().element);
    expect(field().element.selectionStart).toBe(field().element.value.indexOf('}'));
  } finally {
    w.unmount();
  }
});

it('checks listed values and refuses empty or oversized enum lists', () => {
  const listed = JSON.stringify({ type: 'object', properties: { state: { enum: ['open', 'closed'] } } });
  expect(run('{"state":"open"}', listed).issues).toEqual([]);
  expect(run('{"state":"shut"}', listed).issues).toEqual(['$["state"] must be one of the listed values.']);
  // The spelling of a number does not decide an enum match.
  const sizes = JSON.stringify({ enum: [1, 2] });
  expect(validateSchema(parse('1.00').root, sizes)).toEqual([]);
  expect(validateSchema(parse('3').root, sizes)).toEqual(['$ must be one of the listed values.']);
  for (const bad of ['{"enum":[]}', '{"enum":"open"}', '{"enum":[' + '1,'.repeat(128) + '1]}'])
    expect(() => validateSchema(parse('1').root, bad), bad).toThrow();
});

it('suggests the missing keys of the object at the caret and listed values for its string', () => {
  const source = '{"id":1,"state":"open"}';
  const rows = indexDocument(source, parse(source));
  const listing = JSON.stringify({
    type: 'object',
    required: ['id'],
    properties: { id: {}, name: {}, state: { enum: ['open', 'shut', 'mixed'] }, paid: { type: 'boolean' }, note: {} },
  });
  const pick = (at: number) => schemaSuggestions(source, rows, at, listing).map((s) => s.label);
  // Inside the object, right after the comma of a finished pair, the keys the schema still misses come first.
  expect(pick(source.indexOf(':') + 3)).toEqual(['name', 'paid', 'note']);
  // Inside a key name, a choice renames that key instead of adding another one.
  const rename = schemaSuggestions(source, rows, source.indexOf('state') + 1, listing);
  expect(rename[0]).toEqual({ label: 'name', text: 'name', from: source.indexOf('"state"') + 1, to: source.indexOf('":"') });
  // Inside the listed string, the values of the schema replace its content, without the value already there.
  const values = schemaSuggestions(source, rows, source.indexOf('open') + 1, listing);
  expect(values).toEqual([
    { label: 'shut', text: 'shut', from: source.indexOf('"open"') + 1, to: source.indexOf('"open"') + 5 },
    { label: 'mixed', text: 'mixed', from: source.indexOf('"open"') + 1, to: source.indexOf('"open"') + 5 },
  ]);
  // A caret just past a key name offers the same choices as a rename of that key.
  expect(pick(source.indexOf('"open"') - 1)).toEqual(['name', 'paid', 'note']);
  expect(schemaSuggestions(source, rows, source.indexOf('"open"') + 2, '')).toEqual([]);
  expect(schemaSuggestions(source, rows, source.indexOf('"open"') + 2, '{"pattern":"a"}')).toEqual([]);
  // A deep $ref still leads to the choices.
  const deep = JSON.stringify({
    $defs: { state: { enum: ['open', 'shut'] }, item: { type: 'object', properties: { state: { $ref: '#/$defs/state' } } } },
    type: 'array',
    items: { $ref: '#/$defs/item' },
  });
  const list = '[{"state":"open"}]';
  const listRows = indexDocument(list, parse(list));
  expect(schemaSuggestions(list, listRows, list.indexOf('open') + 1, deep).map((s) => s.label)).toEqual(['shut']);
});

it('says in plain words whether an answer fits a schema, naming the first mismatch', () => {
  const shape = JSON.stringify({ type: 'object', required: ['id'], properties: { id: { type: 'integer' } } });
  expect(schemaVerdict('{"id":7}', shape)).toBe('The answer fits the schema.');
  expect(schemaVerdict('{"id":"seven"}', shape)).toBe('First mismatch — $["id"] expects integer.');
  expect(schemaVerdict('[]', shape)).toBe('First mismatch — $ expects object.');
  expect(schemaVerdict('nope', shape)).toContain('The answer is not JSON that can be read.');
  expect(schemaVerdict('{"id":1,"id":2}', shape)).toContain('repeats a key');
  expect(schemaVerdict('{"id":1}', '{"pattern":"a"}')).toContain('Check the schema first.');
});
