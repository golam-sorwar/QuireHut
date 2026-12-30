import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { decodeLink } from '@/notes/links/place';
import NoteLinks from '@/notes/links/NoteLinks.vue';
import { note } from './workspace-examples';

const { send, openLinked } = vi.hoisted(() => ({ send: vi.fn(), openLinked: vi.fn() }));
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call: send }));
vi.mock('@/notes/jump', () => ({ openLinked }));
enableAutoUnmount(afterEach);

const place = {
  id: 'a'.repeat(32),
  key: '47d57217-d353-46c8-a66c-ad48a85185cb',
  name: 'orders.xlsx',
  sheet: 'Late',
  cells: 'B7:C9',
};
const raw = JSON.stringify({ version: 1, ...place });

function show(links = [raw], save: () => Promise<boolean> = async () => true) {
  return mount(NoteLinks, {
    props: { note: { ...note, links }, save },
    attachTo: document.body,
    global: { stubs: { teleport: true } },
  });
}
async function click(wrapper: ReturnType<typeof show>, text: string) {
  const button = wrapper.findAll('button').find((b) => b.text().trim() === text || b.attributes('aria-label') === text);
  if (!button) throw new Error('Missing button ' + text + ' in ' + wrapper.text());
  await button.trigger('click');
  await flushPromises();
}

beforeEach(() => {
  vi.resetAllMocks();
  send.mockImplementation(async (name: string, ask: { handles?: string[]; kind?: string }) => {
    if (name === 'placeStatus') return 'changed';
    if (name === 'pickFiles')
      return [{ name: 'orders.xlsx', handle: 'handle-2', revision: 'r2', bytes: 9, error: null, info: null }];
    if (name === 'runTool') {
      expect(ask.kind).toBe('table.link');
      return {
        rows: [
          ['Item', 'Total'],
          ['Desk', '120'],
          ['Lamp', '60'],
        ],
      };
    }
    if (name === 'linkFile') return 'b'.repeat(32);
    if (name === 'forget') return null;
    throw new Error('Unexpected request ' + name);
  });
});

it('offers a reviewed re-link of a changed table and keeps the key until it is confirmed', async () => {
  const wrapper = show();
  await click(wrapper, 'orders.xlsx, Late, B7:C9');
  expect(openLinked).not.toHaveBeenCalled();
  expect(wrapper.text()).toContain('has changed. Review the updated file before opening this link.');
  await click(wrapper, 'Choose the updated file');
  expect(send).toHaveBeenCalledWith('pickFiles', { many: false, kinds: ['file'], only: ['csv', 'tsv', 'xlsx', 'xlsm', 'ods'] });
  expect(wrapper.text()).toContain('Desk');
  expect(wrapper.emitted('links')).toBeUndefined();
  expect(send).not.toHaveBeenCalledWith('linkFile', expect.anything());
  await click(wrapper, 'Link the updated file');
  const links = wrapper.emitted<[string[]]>('links')!.at(-1)![0];
  expect(send).toHaveBeenCalledWith('linkFile', { handle: 'handle-2' });
  const relinked = decodeLink(links[0]!)!;
  expect(relinked).toMatchObject({ ...place, id: 'b'.repeat(32) });
});

it('leaves a page link to a changed file with only the find and remove choices', async () => {
  const page = { ...place, cells: undefined, sheet: undefined, name: 'contract.pdf', page: 3 };
  const wrapper = show([JSON.stringify({ version: 1, ...page })]);
  await click(wrapper, 'contract.pdf, page 3');
  expect(wrapper.text()).toContain('has changed. Choose the original file to open this link.');
  expect(wrapper.findAll('button').some((b) => b.text().trim() === 'Choose the updated file')).toBe(false);
});

it('keeps the old link when the review is cancelled and releases the opened file', async () => {
  const wrapper = show();
  await click(wrapper, 'orders.xlsx, Late, B7:C9');
  await click(wrapper, 'Choose the updated file');
  await click(wrapper, 'Keep the old link');
  expect(wrapper.emitted('links')).toBeUndefined();
  expect(send).toHaveBeenCalledWith('forget', { handles: ['handle-2'] });
});

it('refuses to apply a reviewed re-link after the note moved on', async () => {
  const wrapper = show();
  await click(wrapper, 'orders.xlsx, Late, B7:C9');
  await click(wrapper, 'Choose the updated file');
  await wrapper.setProps({ note: { ...note, links: [JSON.stringify({ version: 1, ...place, cells: 'C1:D2' })] } });
  await click(wrapper, 'Link the updated file');
  expect(wrapper.text()).toContain('This link changed. Review the file again.');
  expect(wrapper.emitted('links')).toBeUndefined();
  expect(send).not.toHaveBeenCalledWith('linkFile', expect.anything());
});

it('refuses an updated file of another format instead of linking it blindly', async () => {
  send.mockImplementation(async (name: string) => {
    if (name === 'placeStatus') return 'changed';
    if (name === 'pickFiles')
      return [{ name: 'orders.csv', handle: 'handle-3', revision: 'r3', bytes: 9, error: null, info: null }];
    if (name === 'forget') return null;
    throw new Error('Unexpected request ' + name);
  });
  const wrapper = show();
  await click(wrapper, 'orders.xlsx, Late, B7:C9');
  await click(wrapper, 'Choose the updated file');
  expect(wrapper.text()).toContain('Choose a readable file of the same format with the same sheet and cells.');
  expect(wrapper.emitted('links')).toBeUndefined();
  expect(wrapper.text()).not.toContain('Desk');
  expect(send).toHaveBeenCalledWith('forget', { handles: ['handle-3'] });
});

it('holds the note until its save succeeds before any re-link work', async () => {
  const wrapper = show([raw], async () => false);
  await click(wrapper, 'orders.xlsx, Late, B7:C9');
  expect(send).not.toHaveBeenCalled();
  await wrapper.setProps({ save: async () => true });
  await click(wrapper, 'orders.xlsx, Late, B7:C9');
  expect(send).toHaveBeenCalledWith('placeStatus', { id: place.id });
});
