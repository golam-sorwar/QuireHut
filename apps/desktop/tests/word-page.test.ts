import { write } from './word-hand';
import { flushPromises, mount } from '@vue/test-utils';
import { beforeEach, expect, it, vi } from 'vitest';
import WordReview from '@/words/WordReview.vue';
import WordPicture from '@/words/WordPicture.vue';
import { savers } from '@/lib/store';

const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));
beforeEach(() => localStorage.clear());

async function setup(blocks: object[], pages: () => unknown = () => ({ count: 3 })) {
  call.mockReset().mockImplementation(async (op, args) => {
    if (op === 'pickSave') return { grant: 'copy' };
    if (args?.kind === 'words.draft') return null;
    if (args?.kind === 'words.read') return { blocks, revision: 'check', comments: true };
    if (args?.kind === 'words.pages') return pages();
    return { warnings: [] };
  });
  const ui = mount(WordReview, { props: { id: 'page' }, attachTo: document.body });
  await flushPromises();
  return ui;
}
const saved = async () => {
  await savers.get('page')?.();
  return call.mock.calls.filter(([, a]) => a.kind === 'words.save').at(-1)?.[1].params.blocks;
};
const counted = () => call.mock.calls.filter(([, a]) => a?.kind === 'words.pages').length;

it('lists the headings while they are written, and saves no lines of its own', async () => {
  const ui = await setup([
    { text: 'Intro', locked: false, source: 0 },
    { text: 'First', locked: false, source: 1, heading: 1 },
    { text: 'Deep', locked: false, source: 2, heading: 4 },
  ]);
  const menu = async (...names: string[]) => {
    for (const name of names) await ui.get(`.studio-head [aria-label="${name}"], .titles button:nth-child(4)`).trigger('click');
  };
  await menu('Insert');
  await ui
    .findAll('.menu-list button')
    .find((b) => b.text() === 'Contents list')!
    .trigger('click');
  await flushPromises();
  const list = ui.get('[aria-label="Contents list"].contents');
  expect(list.findAll('button').map((b) => b.text())).toEqual(['First1', 'Remove list']);
  await list.get('select').setValue('4');
  expect(list.findAll('button').map((b) => b.text())).toEqual(['First1', 'Deep1', 'Remove list']);
  const block = (await saved()).find((b: { contents?: object }) => b.contents);
  expect(block).toEqual({ text: '', locked: false, contents: { title: 'Contents', levels: 4 } });
  await list.findAll('button').at(-1)!.trigger('click');
  expect((await saved()).some((b: { contents?: object }) => b.contents)).toBe(false);
  ui.unmount();
});

it('counts the pages of a draft after a pause, and asks a slow document only on request', async () => {
  vi.useFakeTimers();
  localStorage.setItem('quirehut-studio-layout', JSON.stringify({ 'document.pages': false }));
  let wait = 0;
  const ui = await setup([{ text: 'One', locked: false, source: 0 }], () => {
    vi.setSystemTime(Date.now() + wait);
    return { count: 3 };
  });
  expect(counted()).toBe(0);
  await vi.advanceTimersByTimeAsync(3100);
  expect(ui.get('.status-bar').text()).toContain('3 pages');
  wait = 5000;
  await write(ui.get('[aria-label="Paragraph 1"]'), 'One two');
  expect(ui.get('.status-bar').text()).toContain('About 3 pages');
  await vi.advanceTimersByTimeAsync(3100);
  expect(counted()).toBe(2);
  await write(ui.get('[aria-label="Paragraph 1"]'), 'One two three');
  await vi.advanceTimersByTimeAsync(20000);
  expect(counted()).toBe(2);
  await ui
    .findAll('.status-bar button')
    .find((b) => b.text().includes('pages'))!
    .trigger('click');
  await vi.advanceTimersByTimeAsync(10);
  expect(counted()).toBe(3);
  ui.unmount();
  vi.useRealTimers();
});

it('shows the tools of a table only while a person works in it', async () => {
  const table = { header: false, rows: [['A', 'B']] };
  const ui = await setup([
    { text: 'One', locked: false, source: 0 },
    { text: 'A\tB', locked: false, source: 1, table },
    { text: 'A\tB', locked: false, source: 2, table: { ...table, original: true } },
  ]);
  expect(ui.find('.data details').exists()).toBe(false);
  expect(ui.find('.data small').exists()).toBe(false);
  await ui.get('[aria-label="Table 2"]').trigger('focusin');
  expect(ui.findAll('.data details')).toHaveLength(1);
  await ui.get('[aria-label="Table 3"]').trigger('focusin');
  expect(ui.find('.data details').exists()).toBe(false);
  ui.unmount();
});

it('resizes a picture with the mouse in one step, within its limits', async () => {
  const picture = { data: '', description: 'Plan', width: 200 };
  const ui = mount(WordPicture, { props: { picture, disabled: false } });
  const grip = ui.get('.grip');
  await grip.trigger('pointerdown', { clientX: 100 });
  await grip.trigger('pointermove', { clientX: 130 });
  await grip.trigger('pointermove', { clientX: 150 });
  expect(ui.get('img').attributes('width')).toBe('250');
  expect(ui.emitted('change')).toBeUndefined();
  await grip.trigger('pointerup');
  expect(ui.emitted('change')).toEqual([[{ ...picture, width: 250 }]]);
  await grip.trigger('pointerdown', { clientX: 100 });
  await grip.trigger('pointermove', { clientX: 5000 });
  await grip.trigger('pointerup');
  expect(ui.emitted('change')!.at(-1)).toEqual([{ ...picture, width: 600 }]);
});

it('uses the live page count without asking for an unused PDF after a pause', async () => {
  vi.useFakeTimers();
  const ui = await setup([{ text: 'One', locked: false, source: 0 }]);
  try {
    expect(ui.get('.status-bar').text()).toContain('Page 1 of 1');
    await vi.advanceTimersByTimeAsync(3500);
    expect(counted()).toBe(0);
    await write(ui.get('[aria-label="Paragraph 1"]'), 'Edited');
    await vi.advanceTimersByTimeAsync(3500);
    expect(counted()).toBe(0);
  } finally {
    ui.unmount();
    vi.useRealTimers();
  }
});
