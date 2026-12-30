import { mount } from '@vue/test-utils';
import { expect, it } from 'vitest';
import Explorer from '@/components/studio/Explorer.vue';
import { indexDocument, parse, path } from '@/lib/studio/document';
import { query } from '@/lib/studio/query';

const source = '{"items":[{"x.y":9007199254740992,"active":false},{"x.y":9007199254740993,"active":true}],"0":-0}';
const rows = indexDocument(source, parse(source));
function values(expression: string, text = source) {
  return query(expression, indexDocument(text, parse(text)), text).map((row) => text.slice(row.start, row.end));
}

it('executes copied paths, quoted keys, indexes, wildcards and descendant names in source order', () => {
  for (const row of rows) expect(values(path(rows, row, true))).toEqual([source.slice(row.start, row.end)]);
  expect(values(`$.items[*]['x.y']`)).toEqual(['9007199254740992', '9007199254740993']);
  expect(values('$.items[-1].active')).toEqual(['true']);
  expect(values('$..active')).toEqual(['false', 'true']);
  expect(values('$[0]')).toEqual([]);
  expect(values('$["0"]')).toEqual(['-0']);
  expect(values('$["__proto__"]["\\u0061"]', '{"__proto__":{"a":123}}')).toEqual(['123']);
  expect(values('$["constructor"]', '{}')).toEqual([]);
});

it('compares filters without rounding or coercing scalars and returns the original tokens', () => {
  expect(values('$.items[?(@["x.y"] > 9007199254740992)].active')).toEqual(['true']);
  expect(values('$.items[?@.active == false]["x.y"]')).toEqual(['9007199254740992']);
  const numbers = '[0,-0,1.00,1e0,1e400,-1e-400,1e-400,"1",null]';
  expect(values('$[?(@ == 0)]', numbers)).toEqual(['0', '-0']);
  expect(values('$[?(@ == 1)]', numbers)).toEqual(['1.00', '1e0']);
  expect(values('$[?(@ >= 1.01)]', numbers)).toEqual(['1e400']);
  expect(values('$[?(@ < 0)]', numbers)).toEqual(['-1e-400']);
  expect(values('$[?(@ <= -1.001)]', '[-1.0001,-1.0010,-1.1,-10]')).toEqual(['-1.0010', '-1.1', '-10']);
  expect(values('$[?(@ != 1)]', '[1,1.00,1.001,"1"]')).toEqual(['1.001', '"1"']);
  expect(values('$[?(@ == "1")]', numbers)).toEqual(['"1"']);
  expect(values('$[?(@ == null)]', numbers)).toEqual(['null']);
});

it('refuses ambiguous paths, scripts, unsupported syntax and excessive work instead of returning partial results', () => {
  expect(() => values('$.a', '{"a":1,"\\u0061":2}')).toThrow(/repeated/i);
  for (const text of [
    '',
    '?',
    '$.items[01]',
    '$[1:2]',
    '$..',
    '$.none[?(@.x())]',
    '$[?(@ == 1 || true)]',
    '$[?(@.x =~ /a/)]',
    '$' + '.a'.repeat(65),
    '$.' + 'a'.repeat(2048),
  ])
    expect(() => values(text), text).toThrow();
});

it('builds a filter, reveals matching source ranges and withdraws stale or invalid results', async () => {
  const w = mount(Explorer, { props: { rows, source, graph: false } });
  const click = (label: string) =>
    w
      .findAll('button')
      .find((b) => b.text() === label)!
      .trigger('click');
  await click('JSONPath');
  const input = w.get<HTMLInputElement>('[aria-label="JSONPath query"]');
  await input.setValue('$.items');
  await click('Filter');
  await w.get('[aria-label="Filter field"]').setValue('x.y');
  await w.get('[aria-label="Filter operator"]').setValue('>');
  await w.get('[aria-label="Filter JSON value"]').setValue('9007199254740992');
  await click('Add filter');
  expect(input.element.value).toContain('@["x.y"]');
  expect(w.findAll('.twig')).toHaveLength(1);
  await w.get('.twig button[aria-pressed]').trigger('click');
  expect(w.emitted('reveal')?.at(-1)?.[0]).toEqual(rows[5]);
  await click('Copy matches');
  expect(w.emitted('copy')?.[0]).toEqual(['[{"x.y":9007199254740993,"active":true}]']);
  await input.setValue('$[!');
  expect(w.text()).not.toContain('Copy matches');
  await click('Run');
  expect(w.get('[role="alert"]').text()).toMatch(/JSONPath/);
  expect(w.findAll('.twig')).toHaveLength(0);
  await input.setValue('$.items[*]');
  await input.trigger('keydown.enter');
  expect(w.findAll('.twig')).toHaveLength(2);
  await w.setProps({ source: '[]', rows: indexDocument('[]', parse('[]')) });
  expect(w.text()).not.toContain('Copy matches');
  w.unmount();
});
