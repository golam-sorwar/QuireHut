import { mount } from '@vue/test-utils';
import { expect, it, vi } from 'vitest';
import PageRuler from '@/words/PageRuler.vue';
import { moved, placeOf, ticks } from '@/words/ruler';
import type { Paper } from '@/words/review';

vi.mock('@/lib/store', () => ({ settings: { units: 'in' } }));
const paper = {
  width: 12240,
  height: 15840,
  top: 1440,
  bottom: 1440,
  left: 1440,
  right: 1440,
  binding: 0,
} as Paper;
const none = { indent: 0, right: 0, first: 0 };

it('counts from the margin to both sides', () => {
  const whole = ticks(paper, 'in').filter((t) => t.label !== undefined);
  expect(whole.map((t) => t.label)).toEqual(['1', '', '1', '2', '3', '4', '5', '6', '7']);
  expect(whole[1]!.at).toBe(1440);
  expect(ticks(paper, 'mm').find((t) => t.label === '10')!.at).toBeCloseTo(1440 - 567, 0);
});

it('always leaves room for words between margins and indents', () => {
  expect(moved('leftMargin', 99999, paper, none)).toBe(12240 - 1440 - 1134);
  expect(moved('leftMargin', -50, paper, none)).toBe(0);
  expect(moved('rightMargin', 0, paper, none)).toBe(12240 - 1440 - 1134);
  expect(moved('right', 0, paper, { ...none, indent: 4000 })).toBe(9360 - 4000 - 720);
  expect(moved('indent', 0, paper, { ...none, first: -360 })).toBe(360);
  expect(moved('first', 0, paper, { ...none, indent: 720 })).toBe(-720);
  const bound = { ...paper, binding: 500 };
  expect(moved('leftMargin', placeOf('leftMargin', bound, none), bound, none)).toBe(1440);
});

const show = (more: object = {}) =>
  mount(PageRuler, {
    props: {
      paper,
      zoom: 100,
      indents: { indent: 720, right: 0, first: 0 },
      rtl: false,
      margins: true,
      disabled: false,
      ...more,
    },
    attachTo: document.body,
  });
it('moves a mark with the keyboard to the next line of the ruler', async () => {
  const ui = show({ indents: { indent: 700, right: 0, first: 0 } });
  await ui.get('[aria-label="Left indent"]').trigger('keydown', { key: 'ArrowRight' });
  await ui.get('[aria-label="First line"]').trigger('keydown', { key: 'ArrowLeft' });
  await ui.get('[aria-label="Left margin"]').trigger('keydown', { key: 'ArrowLeft' });
  await ui.get('[aria-label="Right margin"]').trigger('keydown', { key: 'ArrowRight' });
  expect(ui.emitted('indent')).toEqual([[{ indent: 810 }], [{ first: -90 }]]);
  expect(ui.emitted('margin')).toEqual([
    ['left', 1350],
    ['right', 1530],
  ]);
  ui.unmount();
});
it('changes the document once, when a mark is let go, and not at all after Escape', async () => {
  const ui = show();
  const mark = ui.get('[aria-label="Left indent"]');
  const from = 96 + 48;
  const drag = async (end: string, more: object) => {
    await mark.trigger('pointerdown', { button: 0, clientX: from });
    await mark.trigger('pointermove', { clientX: from + 20 });
    await mark.trigger('pointermove', { clientX: from + 48 });
    expect(ui.emitted('indent')).toBe(before);
    expect(ui.get('output').text()).toBe('1 in');
    await mark.trigger(end, more);
    expect(ui.find('output').exists()).toBe(false);
  };
  let before = ui.emitted('indent');
  await drag('keydown', { key: 'Escape' });
  expect(ui.emitted('indent')).toBeUndefined();
  await drag('pointerup', { clientX: from + 48 });
  expect(ui.emitted('indent')).toEqual([[{ indent: 1440 }]]);
  before = ui.emitted('indent');
  ui.unmount();
});
it('turns the marks of a paragraph from the right around, and leaves the margins', async () => {
  const ui = show({ rtl: true });
  const left = (name: string) => parseFloat((ui.get(`[aria-label="${name}"]`).element as HTMLElement).style.left);
  expect(left('Left indent')).toBe((12240 - 1440 - 720) / 15);
  expect(left('Left margin')).toBe(96);
  ui.unmount();
});
it('has no indents where a table stands, and no margins in a protected document', () => {
  const ui = show({ indents: undefined, margins: false });
  expect(ui.findAll('[role=slider]')).toHaveLength(0);
  ui.unmount();
});

it('keeps the minimum width of each column and reports usable keyboard limits', async () => {
  const columns = { ...paper, columns: 3, gap: 360 };
  const max = paper.width - paper.left - 3 * 720 - 2 * columns.gap;
  const ui = show({ paper: columns });
  const control = ui.get('[aria-label="Right margin"]');
  expect(control.attributes('aria-valuemin')).toBe('0');
  expect(control.attributes('aria-valuemax')).toBe(String(max));
  await control.trigger('keydown', { key: 'End' });
  await control.trigger('keydown', { key: 'Home' });
  expect(ui.emitted('margin')).toEqual([
    ['right', max],
    ['right', 0],
  ]);
  expect(moved('rightMargin', -1, columns, none)).toBe(max);
  ui.unmount();
});
