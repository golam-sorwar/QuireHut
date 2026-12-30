import { mount } from '@vue/test-utils';
import { expect, it } from 'vitest';
import { defaults, type Options } from '@/lib/studio/document';
import { processDocument } from '@/lib/studio/engine';
import JsonStudio from '@/components/studio/JsonStudio.vue';

const patch = (source: string, secondary: string, options: Partial<Options> = {}) =>
  processDocument({ mode: 'Compare', source, secondary, options: { ...defaults, patch: true, ...options } });

it('escapes pointers, removes array tails in reverse and keeps untouched numbers as written', () => {
  const r = patch('{"x/y~":[1.00,2,3,4],"":true}', '{"x/y~":[1,1e400],"":true,"__proto__":9007199254740993}');
  expect(r.error).toBe('');
  expect(r.output).toBe(
    '[{"op":"replace","path":"/x~1y~0/1","value":1e400},{"op":"add","path":"/__proto__","value":9007199254740993},' +
      '{"op":"remove","path":"/x~1y~0/3"},{"op":"remove","path":"/x~1y~0/2"}]',
  );
  expect(r.applied).toBe('{"x/y~":[1.00,1e400],"":true,"__proto__":9007199254740993}');
  expect(patch('[]', '[null,1.20]').applied).toBe('[null,1.20]');
  expect(patch('{"":1}', '{"":2}').output).toContain('"path":"/"');
  expect(patch('1', '1.00').output).toBe('[]');
});

it('previews merge deletion and whole arrays but refuses an unrepresentable null property', () => {
  const options = { mergePatch: true };
  const r = patch('{"keep":-0,"object":{"a":1,"b":2},"list":[1]}', '{"keep":0,"object":{"a":2},"list":[null,1e400]}', options);
  expect(r.error).toBe('');
  expect(JSON.parse(r.output)).toEqual({ object: { a: 2, b: null }, list: [null, Infinity] });
  expect(r.applied).toBe('{"keep":-0,"object":{"a":2},"list":[null,1e400]}');
  expect(patch('{}', '{"n":{"deep":null}}', options).error).toContain('JSON Patch');
  expect(patch('{"n":null}', '{"n":null,"new":1}', options).output).toBe('{"new":1}');
  expect(patch('true', 'null', options).output).toBe('null');
  expect(patch('[]', '{}', options).applied).toBe('{}');
});

it('limits a patch to the selected subtree, rejects duplicate keys and suppresses patch output during keyed matching', () => {
  expect(patch('{ "a": [1], "b": -0 }', '[2]', { scope: 1 }).applied).toBe('{ "a": [2], "b": -0 }');
  expect(patch('{"a":1,"a":2}', '{}').output).toBe('');
  expect(patch('[{"id":1}]', '[{"id":2}]', { matchKey: 'id' }).applied).toBe('');
});

it('applies only the reviewed comparison, supports Undo and withdraws the action for invalid input', async () => {
  const w = mount(JsonStudio, { props: { initial: 'compare' } });
  const left = w.get('#u01-input');
  const right = w.get('#u01-secondary');
  await left.setValue('{"a":1}');
  await right.setValue('{"a":2}');
  await w.get('[aria-controls="json-studio-options"]').trigger('click');
  await w.get('[aria-label="Comparison output"]').setValue('JSON Patch');
  expect(w.get('[data-testid="preview-output"]').text()).toContain('"path":"/a"');
  const review = () =>
    w
      .findAll('button')
      .find((b) => b.text() === 'Review result')!
      .trigger('click');
  await review();
  expect(w.get('[aria-label="Patched input"]').text()).toBe('{"a":2}');
  await w.get('[aria-label="Apply patch"]').trigger('click');
  expect((left.element as HTMLTextAreaElement).value).toBe('{"a":2}');
  await w.get('[aria-label="Undo"]').trigger('click');
  expect((left.element as HTMLTextAreaElement).value).toBe('{"a":1}');
  await review();
  await right.setValue('{"a":');
  expect(w.find('[aria-label="Apply patch"]').exists()).toBe(false);
  w.unmount();
});
