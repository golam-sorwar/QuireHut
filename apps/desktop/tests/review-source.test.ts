import { flushPromises, shallowMount } from '@vue/test-utils';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { defineComponent } from 'vue';
import { useJob } from '@/lib/job';
import * as store from '@/lib/store';
import PrepareView from '@/views/PrepareView.vue';
import ReviewText from '@/views/ReviewText.vue';
import TablesView from '@/views/TablesView.vue';

const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));

const info = { type: 'pdf', pages: [{ width: 600, height: 800 }] };
const file = { handle: 'pdf', revision: '1', name: 'ledger.pdf', bytes: 20, info: null, error: null };
const changed = () => store.documents.value[0]!.session.version++;
const props = () => ({ id: 'tool', files: store.offeredFiles() });
function blocked() {
  expect(call.mock.calls.map(([cmd]) => cmd)).not.toContain('start');
  expect(store.notices.at(-1)).toMatchObject({ tone: 'error', text: expect.stringContaining('document changed') });
}
beforeEach(() => {
  store.tabs.push({
    id: 'doc',
    kind: 'document',
    title: file.name,
    file,
    mode: '',
    session: { session: 'session', version: 1, info, bytes: 20 },
  } as unknown as store.Tab);
  store.activeId.value = 'doc';
  store.show('home');
  call.mockReset().mockImplementation(async (cmd) => {
    if (cmd === 'open') return { session: 'preview', version: 0, info };
    if (cmd === 'recognise') return { page: 0, words: [] };
    if (cmd === 'recipes') return { recipes: [] };
    if (cmd === 'planNeeds') return { clashes: [], steps: [] };
    if (cmd === 'tables')
      return [
        {
          name: 'Ledger',
          columns: 1,
          rows: 1,
          notes: [],
          parts: [],
          cells: [{ row: 0, column: 0, text: 'reviewed', down: 1, across: 1 }],
        },
      ];
  });
});
afterEach(() => {
  store.tabs.splice(1);
  store.activeId.value = 'home';
  store.chooseAnother();
  store.notices.splice(0);
  store.running.delete('tool');
  store.unsaved.delete('tool');
});
it('stops a shared job if even the last reviewed input changed', async () => {
  const w = shallowMount(defineComponent({ setup: () => useJob('tool'), render: () => null }));
  try {
    const files = [file, ...store.offeredFiles()];
    changed();
    await w.vm.run(files, [], '{stem}.pdf');
    blocked();
  } finally {
    w.unmount();
  }
});
it('keeps stale reviewed cells out of exports and Data Studio', async () => {
  const w = shallowMount(TablesView, { props: props() });
  try {
    await w.get('form').trigger('submit');
    await flushPromises();
    expect(w.get('td').text()).toBe('reviewed');
    changed();
    for (const action of ['Create Excel file', 'Create CSV', 'Open in Spreadsheet Studio']) {
      store.notices.splice(0);
      await w
        .findAll('button')
        .find((b) => b.text() === action)!
        .trigger('click');
      blocked();
      expect(store.tabs.some((t) => t.kind === 'tool')).toBe(false);
    }
  } finally {
    w.unmount();
  }
});
it('keeps recognised words off a changed document', async () => {
  const w = shallowMount(ReviewText, { props: props() });
  try {
    await w.get('form').trigger('submit');
    await flushPromises();
    changed();
    await w
      .findAll('button')
      .find((b) => b.text() === 'Create searchable PDF')!
      .trigger('click');
    blocked();
  } finally {
    w.unmount();
  }
});
it('rechecks the reviewed document after planning requirements', async () => {
  const w = shallowMount(PrepareView, { props: { ...props(), preset: '' } });
  try {
    await flushPromises();
    call.mockImplementationOnce(async () => {
      changed();
      return { clashes: [], steps: [] };
    });
    await w.get('form').trigger('submit');
    await flushPromises();
    blocked();
  } finally {
    w.unmount();
  }
});
it('places, moves and sizes the box of a missed word with the keyboard alone', async () => {
  const w = shallowMount(ReviewText, {
    attachTo: document.body,
    props: props(),
    global: { stubs: { TileSurface: { template: '<div><slot /></div>' } } },
  });
  try {
    await w.get('form').trigger('submit');
    await flushPromises();
    const press = async (name: string) => {
      await w
        .findAll('button')
        .find((b) => b.text() === name)!
        .trigger('click');
      await flushPromises();
    };
    const style = () => (w.get('.box').element as HTMLElement).style;
    const size = () => [style().left, style().top, style().width, style().height].map(parseFloat);
    const key = (key: string, more = {}) => w.get('.box').trigger('keydown', { key, ...more });

    await press('Add a missed word');
    await press('Place a word box');
    expect(document.activeElement).toBe(w.get('.box').element);
    const [x, y, wide, high] = size();
    await key('ArrowRight');
    await key('ArrowDown');
    await key('ArrowRight', { altKey: true });
    await key('ArrowUp', { altKey: true, shiftKey: true });
    const moved = size();
    expect(moved[0]).toBeGreaterThan(x!);
    expect(moved[1]).toBeGreaterThan(y!);
    expect(moved[2]).toBeGreaterThan(wide!);
    expect(moved[3]).toBeLessThan(high!);
    // It cannot leave the page.
    for (let i = 0; i < 300; i++) await key('ArrowLeft');
    expect(size()[0]).toBe(0);

    await key('Escape');
    expect(w.find('.box').exists()).toBe(false);
    expect(document.activeElement?.textContent?.trim()).toBe('Add a missed word');

    await press('Add a missed word');
    await press('Place a word box');
    // Enter presses the focused box.
    await w.get('.box').trigger('click');
    await flushPromises();
    expect(w.findAll('.word')).toHaveLength(1);
    expect(document.activeElement).toBe(w.get('input.input').element);
  } finally {
    w.unmount();
  }
});
