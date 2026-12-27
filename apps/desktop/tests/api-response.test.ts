import { expect, it } from 'vitest';
import { parse } from '@/lib/studio/document';
import { checkField, asTable } from '@/components/devtools/api/response';
it('preserves long identifiers and leading zeroes when opening an API response in a sheet', () => {
  const data = parse('[{"order":"000127","ref":9007199254740993},{"ref":2,"note":"=1+1"}]');
  const table = asTable(data);
  expect(table?.headers).toEqual(['order', 'ref', 'note']);
  expect(table?.rows.map((r) => r.sourceRow)).toEqual([2, 3]);
  expect(table?.rows.map((r) => r.cells)).toEqual([
    ['000127', '9007199254740993', ''],
    ['', '2', '=1+1'],
  ]);
  expect(checkField(data.root, '0.ref', '9007199254740993')).toBe(true);
  expect(checkField(data.root, '0.ref', '9007199254740992')).toBe(false);
  expect(checkField(data.root, '1.missing', '')).toBe(false);
});
it('keeps duplicate names and mixed arrays in JSON Studio', () => {
  expect(asTable(parse('[{"id":1,"id":2}]'))).toBeNull();
  expect(asTable(parse('[{},3]'))).toBeNull();
  expect(asTable(parse('[]'))).toBeNull();
  expect(checkField(parse('{"order":{"ok":true}}').root, 'order.ok', 'true')).toBe(true);
});
