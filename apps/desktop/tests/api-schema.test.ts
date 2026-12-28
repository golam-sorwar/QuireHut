import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import ApiStudio from '@/components/devtools/api/ApiWorkspace.vue';
import RunChart from '@/components/devtools/api/RunChart.vue';
import { placeField, question, readSchema } from '@/components/devtools/api/schema';
import * as bridge from '@/lib/bridge';

beforeEach(() => localStorage.clear());
afterEach(() => vi.restoreAllMocks());
const named = (name: string, kind = 'SCALAR') => ({ kind, name, ofType: null });
const sure = (ofType: object) => ({ kind: 'NON_NULL', name: null, ofType });
const field = (name: string, type: object, args: object[] = [], description: string | null = null) => ({
  name,
  description,
  args,
  type,
});
const answer = JSON.stringify({
  data: {
    __schema: {
      queryType: { name: 'Root' },
      mutationType: { name: 'Change' },
      types: [
        {
          kind: 'OBJECT',
          name: 'Root',
          fields: [
            field('order', named('Order', 'OBJECT'), [{ name: 'id', type: sure(named('ID')) }], 'One order'),
            field('version', sure(named('String'))),
          ],
        },
        {
          kind: 'OBJECT',
          name: 'Change',
          fields: [field('cancel', named('Boolean'), [{ name: 'why', type: sure(named('Why', 'ENUM')) }])],
        },
        {
          kind: 'OBJECT',
          name: 'Order',
          fields: [
            field('id', sure(named('ID'))),
            field('total', named('Float')),
            field('lines', sure({ kind: 'LIST', name: null, ofType: sure(named('Line', 'OBJECT')) })),
          ],
        },
        { kind: 'OBJECT', name: 'Line', fields: [field('order', named('Order', 'OBJECT'))] },
        { kind: 'ENUM', name: 'Why', enumValues: [{ name: 'LATE' }] },
        { kind: 'OBJECT', name: '__Type', fields: [] },
      ],
    },
  },
});

it('turns what a server says about itself into fields that can be put into a request', () => {
  const list = readSchema(answer)!;
  expect(list.map((e) => e.group + ' ' + e.name)).toEqual([
    'Query order',
    'Query version',
    'Mutation cancel',
    'Type Order',
    'Type Line',
    'Type Why',
  ]);
  expect(list[0]).toMatchObject({ takes: 'id: ID!', gives: 'Order', text: 'order(id: "") {\n    id\n    total\n  }' });
  expect(list[1]!.text).toBe('version');
  expect(list[2]!.text).toBe('cancel(why: LATE)');
  expect(list[3]!.parts[2]).toMatchObject({ name: 'lines', type: '[Line!]!' });
  for (const wrong of ['', '{}', '[1]', '{"errors":[{"message":"off"}]}', '{"data":{"__schema":{"types":5}}}'])
    expect(readSchema(wrong), wrong).toBeNull();
});
it('finds the place of a new field in a question', () => {
  const put = (source: string, field = 'b') => {
    const at = source.indexOf('|');
    const text = source.replace('|', '');
    const place = placeField(text, at, at, field);
    return text.slice(0, place.from) + place.text + '|' + place.tail + text.slice(place.to);
  };
  expect(put('query {\n  a\n}\n|')).toBe('query {\n  a\n  b|\n}\n');
  expect(put('|query {\n  a\n}')).toBe('query {\n  a\n  b|\n}');
  expect(put('query {\n  a|\n}\n')).toBe('query {\n  a\n  b|\n}\n');
  expect(put('query {\n|\n}\n')).toBe('query {\n  b|\n}\n');
  expect(put('{ a { c | } }', 'd {\n    id\n  }')).toBe('{ a { c \n    d {\n      id\n    }|\n   } }');
  expect(put('query {\n  a(x: "{") # {\n}\n|')).toBe('query {\n  a(x: "{") # {\n  b|\n}\n');
  expect(put('query {}|')).toBe('query {\n  b|\n}');
  // Outside the fields of an operation, the first one gets it: not a fragment, a comment or the value of an argument.
  expect(put('{\n  a\n}\nfragment F on U {\n  id\n|}')).toBe('{\n  a\n  b|\n}\nfragment F on U {\n  id\n}');
  expect(put('fragment F on U {\n  id\n}\nquery Q {\n  a\n}\n|')).toBe('fragment F on U {\n  id\n}\nquery Q {\n  a\n  b|\n}\n');
  expect(put('query {\n  a\n} # }|')).toBe('query {\n  a\n  b|\n} # }');
  expect(put('query ($a: In = {|b: 1}) {\n  x\n}')).toBe('query ($a: In = {b: 1}) {\n  x\n  b|\n}');
  expect(put('{\n  a(x: {|y: 1})\n}')).toBe('{\n  a(x: {y: 1})\n  b|\n}');
  expect(put('{\n  a # not | here }\n}')).toBe('{\n  a # not  here }\n  b|\n}');
  expect(put('{\n  a\n}\nquery Q {\n  c|\n}')).toBe('{\n  a\n}\nquery Q {\n  c\n  b|\n}');
  expect(put('query Q|')).toBe('query Q {\n  b|\n}');
});
it('asks the server for its fields only after a press and inserts a field', async () => {
  const sent: { body: string; method: string }[] = [];
  vi.spyOn(bridge, 'call').mockImplementation((async (
    _: string,
    input: { ask?: { act: string; request: (typeof sent)[number] } },
  ) => {
    if (input?.ask?.act !== 'send') return null;
    sent.push(input.ask.request);
    return { status: 200, headers: [], bytes: answer.length, elapsed: 1, mime: 'application/json', body: answer };
  }) as never);
  const w = mount(ApiStudio, { attachTo: document.body });
  const press = async (name: string) => {
    const b = w.findAll('button').find((b) => b.text().trim() === name || b.attributes('aria-label') === name);
    expect(b, name).toBeDefined();
    await b!.trigger('click');
    await flushPromises();
  };
  await press('Body');
  await w.get('[aria-label="Body type"]').setValue('graphql');
  expect(w.get<HTMLSelectElement>('[aria-label="Method"]').element.value).toBe('POST');
  await press('Schema');
  expect(sent).toHaveLength(0);
  await press('Read fields from the server');
  expect(sent).toMatchObject([{ method: 'POST', body: question }]);
  await w.get('[aria-label="Find in schema"]').setValue('ord');
  expect(w.findAll('.entry').map((b) => b.get('b').text())).toEqual(['order', 'Order', 'Line']);
  await press('Insert order');
  const body = w.get<HTMLTextAreaElement>('[aria-label="Request body"]');
  expect(body.element.value).toBe('query {\n  order(id: "") {\n    id\n    total\n  }\n}\n');
  await w.get('[aria-label="Find in schema"]').setValue('vers');
  body.element.setSelectionRange(10, 10);
  await press('Insert version');
  expect(body.element.value).toContain('query {\n  version');
  // With the cursor after the last brace the next field still goes inside, and one more follows it.
  body.element.setSelectionRange(body.element.value.length, body.element.value.length);
  await press('Insert version');
  await press('Insert version');
  expect(body.element.value).toMatch(/total\n {2}\}\n {2}version\n {2}version\n\}\n$/);
  // Another section keeps what was read.
  await press('Headers');
  await press('Body');
  expect(w.find('[aria-label="Find in schema"]').exists()).toBe(true);
  expect(sent).toHaveLength(1);
  // Another server has other fields.
  const address = w.get<HTMLInputElement>('[aria-label="Address"]');
  const before = address.element.value;
  await address.setValue('http://127.0.0.1:8081/other');
  expect(w.find('[aria-label="Find in schema"]').exists()).toBe(false);
  await address.setValue(before);
  expect(w.find('[aria-label="Find in schema"]').exists()).toBe(true);
  w.unmount();
});
it('draws a long run in at most sixty columns and marks the failed ones', async () => {
  const rows = Array.from({ length: 600 }, (_, i) => ({
    row: i,
    index: 0,
    ok: i !== 25,
    status: 200,
    elapsed: i === 25 ? 90 : 10,
    problem: '',
  }));
  const w = mount(RunChart, { props: { rows } });
  expect(w.findAll('.column')).toHaveLength(60);
  expect(w.findAll('.column.bad')).toHaveLength(1);
  await w.findAll('.column')[2]!.trigger('pointerenter');
  expect(w.get('.tip').text()).toBe('Answers 21–30 · slowest 90 ms · 1 failed');
  expect(w.get('[role="img"]').attributes('aria-label')).toContain('slowest took 90 ms and 1 failed');
  await w.setProps({ rows: rows.slice(0, 3) });
  expect(w.findAll('.column')).toHaveLength(3);
  expect(w.find('.key').exists()).toBe(false);
});
