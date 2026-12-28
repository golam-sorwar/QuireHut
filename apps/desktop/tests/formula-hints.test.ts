import { it, expect } from 'vitest';
import { mount } from '@vue/test-utils';
import FormulaHints from '@/spreadsheet/FormulaHints.vue';
import { suggestions, references } from '@/spreadsheet/functions';

it('suggests supported names without changing numbers, quoted text or finished calls', () => {
  expect(suggestions('=xlo')).toContain('XLOOKUP');
  expect(suggestions('=IF($B7>2,te')).toContain('TEXTJOIN');
  for (const s of ['xlo', '=SUM(A1', '=IF(A1,"TE', '=A1+"UPPER"', '=XLOOKUP(']) expect(suggestions(s)).toEqual([]);
});
it('colours relative and absolute references consistently, including quoted sheet names', () => {
  const raw = '=IF($B$5=3,"B5",SUM(B5:C7,\'Other sheet\'!A4))';
  const parts = references(raw);
  expect(parts.map((t) => t.text).join('')).toBe(raw);
  expect(parts.filter((t) => t.colour !== undefined).map((t) => t.text)).toEqual(['$B$5', 'B5:C7', "'Other sheet'!A4"]);
  expect(
    references('=B5+$B$5')
      .filter((t) => t.colour !== undefined)
      .map((t) => t.colour),
  ).toEqual([0, 0]);
});
it('completes just the typed prefix with a native keyboard target', async () => {
  const ui = mount(FormulaHints, { props: { value: '=IF(A1>1,up' } });
  await ui.get('button[aria-label="Insert UPPER"]').trigger('click');
  expect(ui.emitted('choose')).toEqual([['=IF(A1>1,UPPER(']]);
  ui.unmount();
});
