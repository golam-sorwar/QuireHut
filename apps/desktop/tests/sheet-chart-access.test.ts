import { flushPromises, mount } from '@vue/test-utils';
import { expect, it, vi } from 'vitest';
import ChartPanel from '@/spreadsheet/ChartPanel.vue';
import FigureDrawing from '@/spreadsheet/FigureDrawing.vue';
import PrintSheet from '@/spreadsheet/PrintSheet.vue';
import SheetCharts from '@/spreadsheet/SheetCharts.vue';
import SummaryChart from '@/spreadsheet/SummaryChart.vue';
import type { Look } from '@/spreadsheet/figure';

const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));

const look: Look = {
  kind: 'Line',
  title: 'Sales',
  firstRow: 1,
  lastRow: 6,
  firstColumn: 1,
  lastColumn: 3,
  names: true,
  labels: true,
  legend: true,
  colours: ['#404040', '#404040'],
  across: false,
  values: false,
  trend: false,
  xTitle: '',
  yTitle: '',
  min: null,
  max: null,
};
const data = {
  series: [
    { name: 'Tea', values: [1, 2, null, 4, 5] },
    { name: 'Milk', values: [3, 4, 6, 8, 7] },
  ],
  labels: ['Mon', 'Tue', 'Wed', 'Thu', 'Fri'],
  places: [1, 2, 3, 4, 5],
};
const draw = (kind: Look['kind']) => mount(FigureDrawing, { props: { look: { ...look, kind }, data, width: 480, height: 300 } });

it.each(['Line', 'Area'] as const)(
  'keeps the same %s dash across a gap and matches the key even with identical colours',
  (kind) => {
    const w = draw(kind);
    const lines = w.findAll('path.line').map((l) => l.attributes('stroke-dasharray'));
    expect(lines).toHaveLength(3);
    expect(lines[0]).toBe(lines[1]);
    expect(lines[0]).not.toBe(lines[2]);
    expect(w.findAll('g line').map((l) => l.attributes('stroke-dasharray'))).toEqual([lines[0], lines[2]]);
    w.unmount();
  },
);

it.each(['Bar', 'Stacked', 'Column', 'Pie'] as const)('matches %s patterns to the legend without relying on colour', (kind) => {
  const w = draw(kind);
  const key = w.findAll('g rect').map((r) => r.attributes('fill'));
  const marks = w.findAll('svg > path').map((p) => p.attributes('fill'));
  expect(key[0]).not.toBe(key[1]);
  expect(marks.slice(0, 2)).toEqual(key.slice(0, 2));
  if (kind === 'Pie') expect(marks[2]).toBe(key[3]);
  for (const fill of key) expect(w.find(`pattern[id="${fill!.slice(5, -1)}"]`).exists()).toBe(true);
  w.unmount();
});

it('uses distinct point shapes and describes available values without counting missing coordinates', async () => {
  const w = draw('Scatter');
  const points = w.findAll('path[data-tip]');
  expect(points).toHaveLength(9);
  expect(points[0]!.attributes('d')).not.toBe(points[4]!.attributes('d'));
  await w.setProps({ data: { ...data, places: [1, 2, 3, null, 5] } });
  expect(w.get('svg').attributes('aria-describedby')).toBe(w.get('desc').attributes('id'));
  expect(w.get('desc').text()).toContain('Tea: 3 values');
  expect(w.get('desc').text()).toContain('Milk: 4 values');
  w.unmount();
});

it('connects keyboard focus to the same summary as chart settings, separately for each chart', () => {
  const chart = {
    id: 3,
    row: 1,
    column: 1,
    place: { row: 1, column: 1, x: 0, y: 0, width: 480, height: 300 },
    look,
    data,
    own: true,
  };
  const layer = mount(SheetCharts, {
    props: {
      charts: [chart, { ...chart, id: 4 }],
      scale: 1,
      editable: false,
      top: () => 0,
      left: () => 0,
      cellAt: () => ({ row: 1, column: 1, x: 0, y: 0 }),
    },
  });
  const panel = mount(ChartPanel, { props: { chart, busy: false } });
  const summary = panel.get('details p').text();
  expect(summary).toContain('Tea: 4 values, lowest 1, highest 5');
  const ids = layer.findAll('[role=group]').map((group) => {
    const desc = group.get('desc');
    expect(group.attributes('aria-describedby')?.split(' ')).toContain(desc.attributes('id'));
    expect(desc.text()).toBe(summary);
    return desc.attributes('id');
  });
  expect(new Set(ids).size).toBe(2);
  layer.unmount();
  panel.unmount();
});

it('keeps sixteen same-coloured series apart by their mark, dash or shape alone', () => {
  const series = Array.from({ length: 16 }, (_, i) => ({ name: `S${i + 1}`, values: [1, 2, 3] }));
  const many = { ...data, series };
  const same = { ...look, colours: Array.from({ length: 16 }, () => '#404040') };
  const line = mount(FigureDrawing, { props: { look: { ...same, kind: 'Line' }, data: many, width: 640, height: 320 } });
  expect(new Set(line.findAll('path.line').map((l) => l.attributes('stroke-dasharray'))).size).toBe(16);
  line.unmount();
  const column = mount(FigureDrawing, { props: { look: { ...same, kind: 'Column' }, data: many, width: 640, height: 320 } });
  const key = column.findAll('g rect').map((r) => r.attributes('fill'));
  expect(key).toHaveLength(16);
  const tiles = key.map((fill) => column.find(`pattern[id="${fill!.slice(5, -1)}"]`));
  expect(tiles.every((tile) => tile.exists())).toBe(true);
  // One series keeps the plain tile; every other tile carries its own mark.
  expect(tiles.filter((tile) => tile.find('path').exists())).toHaveLength(15);
  expect(new Set(tiles.filter((tile) => tile.find('path').exists()).map((tile) => tile.find('path').attributes('d'))).size).toBe(
    15,
  );
  column.unmount();
  const scatter = mount(FigureDrawing, { props: { look: { ...same, kind: 'Scatter' }, data: many, width: 640, height: 320 } });
  expect(new Set(scatter.findAll('path[data-tip]').map((p) => p.attributes('d'))).size).toBe(16);
  scatter.unmount();
});

it('saves patterns, alt text and only the plotted groups in SVG, without claiming they are saved in Excel', async () => {
  const w = mount(SummaryChart, {
    props: {
      title: 'Orders',
      edit: true,
      handle: 'source',
      config: { rows: 1, columns: 2, values: 3, calc: 'sum', period: 'display' },
      data: {
        columns: ['Tea', 'Milk'],
        rows: [
          { label: 'Mon', values: [1, 2], total: 3 },
          { label: 'Missing', values: [null, null], total: null },
        ],
        totals: [1, 2],
        total: 3,
        count: 2,
        skipped: 0,
      },
    },
  });
  await w.get('[aria-label="Alt text for SVG"]').setValue('Tea < Milk');
  call.mockResolvedValueOnce({ grant: 'picture' }).mockResolvedValueOnce({ bytes: 1 });
  await w
    .findAll('button')
    .find((b) => b.text() === 'Save chart as SVG')!
    .trigger('click');
  await flushPromises();
  const text = call.mock.calls[1]![1].params.content;
  const svg = new DOMParser().parseFromString(text, 'image/svg+xml');
  expect(svg.querySelector('title')?.textContent).toBe('Tea < Milk');
  expect(svg.querySelector('desc')?.textContent).toContain('Mon: Tea 1, Milk 2');
  expect(text).not.toContain('Missing');
  expect(svg.querySelectorAll('pattern')).toHaveLength(2);
  const pattern = svg.querySelectorAll('pattern')[1]!;
  expect(pattern.querySelector('path')).not.toBeNull();
  expect(svg.querySelectorAll(`rect[fill="url(#${pattern.id})"]`)).toHaveLength(2);
  expect(w.text()).toContain('Excel does not include');
  w.unmount();
});

it('explains the print omission at the Print button for selected cells and all sheets, not on the paper', async () => {
  const w = mount(PrintSheet, {
    attachTo: document.body,
    props: {
      address: 'A1:A2',
      keeps: true,
      busy: false,
      several: true,
      read: async () => [
        {
          page: null,
          data: {
            file: 'Book',
            sheet: 'Plan',
            most: 0,
            columns: [{ source: 1, width: 80 }],
            rows: [{ source: 1, cells: [{ text: 'Sale' }] }],
            titleRows: [],
            titleColumns: [],
            left: { charts: 1, outside: 0, pictures: 2 },
          },
        },
      ],
      keep: async () => true,
    },
  });
  for (const scope of ['selection', 'file']) {
    await w.get('select').setValue(scope);
    await flushPromises();
    const id = w.get('[type=submit]').attributes('aria-describedby');
    expect(w.get(`[id="${id}"]`).text()).toBe('1 chart and 2 pictures are left out of this preview and the printed pages.');
    expect(w.get('.sheet-page').text()).toBe('Sale');
  }
  w.unmount();
});
