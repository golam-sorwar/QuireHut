import { mount } from '@vue/test-utils';
import { expect, it } from 'vitest';
import SheetCharts from '@/spreadsheet/SheetCharts.vue';
import ChartPanel from '@/spreadsheet/ChartPanel.vue';
import FigureDrawing from '@/spreadsheet/FigureDrawing.vue';
import {
  area,
  colourful,
  draw,
  kinds,
  problem,
  ticks,
  trend,
  type Look,
  type SheetChart,
  type Shown,
} from '@/spreadsheet/figure';

const look = (change: Partial<Look> = {}): Look => ({
  kind: 'Column',
  title: 'Sales',
  firstRow: 1,
  lastRow: 5,
  firstColumn: 1,
  lastColumn: 3,
  across: false,
  names: true,
  labels: true,
  colours: colourful.slice(0, 2),
  values: false,
  legend: true,
  trend: false,
  xTitle: '',
  yTitle: '',
  min: null,
  max: null,
  ...change,
});
const data: Shown = {
  labels: ['Jan', 'Feb', 'Mar', 'Apr'],
  places: [1, 2, 3, 4],
  series: [
    { name: 'Tea', values: [10, 20, null, 40] },
    { name: 'Rice', values: [5, -8, 12, 3] },
  ],
};
it('puts round steps around every value', () => {
  expect(ticks(0, 43, 5)).toEqual([0, 10, 20, 30, 40, 50]);
  expect(ticks(-8, 40, 5)).toEqual([-10, 0, 10, 20, 30, 40]);
  expect(ticks(0.1, 0.3, 4)).toEqual([0.1, 0.15, 0.2, 0.25, 0.3]);
  expect(ticks(5, 5, 4).length).toBeGreaterThan(1);
});
it('draws every kind inside its frame, also with empty and negative values', () => {
  for (const [kind] of kinds)
    for (const [w, h] of [
      [480, 288],
      [160, 120],
    ] as const) {
      const v = draw(look({ kind, values: true, trend: true, xTitle: 'Month', yTitle: 'Euro' }), data, w, h);
      const numbers = [
        ...v.bars.flatMap((b) => [b.x, b.y, b.x + b.width, b.y + b.height]),
        ...v.lines.flatMap((l) => (l.path + (l.area ?? '')).match(/-?[\d.]+/g)!.map(Number)),
        ...v.dots.flatMap((d) => [d.x, d.y]),
        ...v.grid.flatMap((l) => [l.x1, l.x2, l.y1, l.y2]),
      ];
      expect(
        numbers.every((n) => Number.isFinite(n) && n >= 0 && n <= 481),
        kind,
      ).toBe(true);
      expect(v.bars.length + v.lines.length + v.dots.length + v.slices.length, kind).toBeGreaterThan(0);
    }
});
it('starts columns at zero, stacks both ways and leaves a gap for a missing value', () => {
  const plain = draw(look(), data, 480, 288),
    zero = plain.grid.find((l) => l.base)!.y1;
  expect(plain.bars).toHaveLength(7);
  for (const b of plain.bars) expect([b.y, b.y + b.height].some((y) => Math.abs(y - zero) < 0.2)).toBe(true);
  const stack = draw(look({ kind: 'Stacked' }), data, 480, 288);
  expect(stack.bars[1]!.y + stack.bars[1]!.height).toBeLessThan(stack.bars[0]!.y);
  expect(draw(look({ kind: 'Line' }), data, 480, 288).lines).toHaveLength(3);
});
it('keeps values within the limits people set', () => {
  const v = draw(look({ min: 0, max: 20 }), data, 480, 288);
  expect(Math.min(...v.bars.map((b) => b.y))).toBeGreaterThanOrEqual(v.plot.y - 0.1);
  expect(v.words.some((w) => w.text === '40')).toBe(false);
});
it('gives one slice to each positive value and a whole circle to a single one', () => {
  const pie = look({ kind: 'Pie', lastColumn: 2, colours: colourful.slice(0, 4) });
  const v = draw(pie, { ...data, series: data.series.slice(0, 1) }, 480, 288);
  expect(v.slices.map((s) => s.tip)).toEqual(['Jan: 10 (14.3%)', 'Feb: 20 (28.6%)', 'Apr: 40 (57.1%)']);
  expect(draw(pie, { labels: ['A'], places: [null], series: [{ name: '', values: [3] }] }, 480, 288).slices[0]!.path).toContain(
    'A',
  );
});
it('finds the line through the points', () => {
  const f = trend([
    { x: 0, y: 1 },
    { x: 1, y: 3 },
    { x: 2, y: 5 },
  ])!;
  expect(f(4)).toBeCloseTo(9);
  expect(trend([{ x: 1, y: 1 }])).toBeUndefined();
});
it('reads addresses and says what is wrong with a choice', () => {
  expect(area('$b$4:A1')).toEqual({ firstRow: 1, lastRow: 4, firstColumn: 1, lastColumn: 2 });
  expect(area('A0')).toBeUndefined();
  expect(area('ZZZ1')).toBeUndefined();
  expect(problem(look())).toBe('');
  expect(problem(look({ kind: 'Pie' }))).toContain('one series');
  expect(problem(look({ lastRow: 1 }))).toContain('more cells');
  expect(problem(look({ lastRow: 2000 }))).toContain('1,000');
  expect(problem(look({ min: 5, max: 5 }))).toContain('below');
});

const chart = (change: Partial<SheetChart> = {}): SheetChart => ({
  id: 3,
  row: 2,
  column: 5,
  place: { row: 2, column: 5, x: 0, y: 0, width: 480, height: 288 },
  look: look(),
  own: true,
  data,
  ...change,
});
const layer = (own: SheetChart, editable = true) =>
  mount(SheetCharts, {
    props: {
      charts: [own],
      left: (c: number) => c * 100,
      top: (r: number) => r * 28,
      cellAt: (x: number, y: number) => ({ row: Math.floor(y / 28), column: Math.floor(x / 100), x: x % 100, y: y % 28 }),
      scale: 1,
      editable,
    },
    attachTo: document.body,
  });
const pointer = (type: string, x: number, y: number) =>
  Object.assign(new MouseEvent(type, { bubbles: true, clientX: x, clientY: y, button: 0 }), { pointerId: 1 });
it('moves and resizes a chart by dragging, and a click moves nothing', async () => {
  const page = layer(chart());
  const box = page.get('.chart').element;
  box.dispatchEvent(pointer('pointerdown', 10, 10));
  box.dispatchEvent(pointer('pointermove', 12, 11));
  box.dispatchEvent(pointer('pointerup', 12, 11));
  expect(page.emitted('place')).toBeUndefined();
  box.dispatchEvent(pointer('pointerdown', 10, 10));
  box.dispatchEvent(pointer('pointermove', 130, 40));
  box.dispatchEvent(pointer('pointerup', 130, 40));
  expect(page.emitted('place')![0]!.slice(1)).toEqual([{ row: 3, column: 6, x: 20, y: 2 }, 480, 288]);
  await page.setProps({ chosen: 3 });
  const corner = page.get('.corner').element;
  corner.dispatchEvent(pointer('pointerdown', 0, 0));
  corner.dispatchEvent(pointer('pointermove', -900, 50));
  corner.dispatchEvent(pointer('pointerup', -900, 50));
  expect(page.emitted('place')![1]!.slice(2)).toEqual([160, 338]);
  page.unmount();
});
it('is moved, opened and removed with the keyboard, and left alone in a locked sheet', async () => {
  const page = layer(chart());
  const box = page.get('.chart');
  await box.trigger('keydown', { key: 'ArrowRight' });
  await box.trigger('keydown', { key: 'ArrowDown', altKey: true });
  await box.trigger('keydown', { key: 'Enter' });
  await box.trigger('keydown', { key: 'Delete' });
  expect(page.emitted('place')!.map((e) => e.slice(2))).toEqual([
    [480, 288],
    [480, 298],
  ]);
  expect(page.emitted('edit')).toEqual([[3]]);
  expect(page.emitted('remove')).toEqual([[3]]);
  page.unmount();
  const locked = layer(chart(), false);
  await locked.get('.chart').trigger('keydown', { key: 'Delete' });
  await locked.get('.chart').trigger('keydown', { key: 'ArrowRight' });
  expect([locked.emitted('remove'), locked.emitted('place')]).toEqual([undefined, undefined]);
  locked.unmount();
});
it('names a chart that can only be kept', () => {
  const page = layer(chart({ look: null, data: null, own: false, title: 'Harvest' }));
  expect(page.text()).toContain('Harvest');
  expect(page.text()).toContain('stays in the file');
  page.unmount();
});
it('shows the values under the pointer', async () => {
  const page = mount(FigureDrawing, { props: { look: look(), data, width: 480, height: 288 }, attachTo: document.body });
  page.element.getBoundingClientRect = () => ({ left: 0, top: 0, width: 480, height: 288 }) as DOMRect;
  page.element.dispatchEvent(pointer('pointermove', 60, 100));
  await page.vm.$nextTick();
  expect(page.get('.tip').text()).toContain('Jan');
  expect(page.get('.tip').text()).toContain('10');
  expect(page.get('svg').attributes('aria-label')).toBe('Sales. Columns. Tea, Rice');
  page.unmount();
});
it('changes the kind, the cells, the colours and the axes of a chart, and refuses what can not be drawn', async () => {
  const page = mount(ChartPanel, { props: { chart: chart(), busy: false }, attachTo: document.body });
  const last = () => page.emitted('change')!.at(-1)![0] as Look;
  await page.findAll('.kinds button')[3]!.trigger('click');
  expect(last().kind).toBe('Line');
  await page.findAll('.kinds button')[5]!.trigger('click');
  expect(page.get('[role=alert]').text()).toContain('one series');
  await page.get('[aria-label="Cells of the chart"]').setValue('B2:C9');
  expect(last()).toMatchObject({ firstRow: 2, lastRow: 9, firstColumn: 2, lastColumn: 3 });
  await page.get('[aria-label="Cells of the chart"]').setValue('here');
  expect(page.get('[role=alert]').text()).toContain('A1:C9');
  await page.get('[aria-label="Colour of Rice"]').setValue('#112233');
  expect(last().colours).toEqual([colourful[0], '#112233']);
  await page.get('input[inputmode=decimal]').setValue('-5');
  expect(last().min).toBe(-5);
  await page.get('[aria-label="Chart title"]').setValue(' New ');
  expect(last().title).toBe('New');
  page.unmount();
  const other = mount(ChartPanel, { props: { chart: chart({ own: false }), busy: false } });
  expect(other.text()).toContain('another program');
  expect(other.findAll('input')).toHaveLength(0);
});
