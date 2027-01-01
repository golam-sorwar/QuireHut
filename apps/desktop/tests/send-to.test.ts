import { describe, it, expect } from 'vitest';
import { literalNote, tableText, destinations, checkedTable, picturePayload } from '@/lib/sendTo';

describe('Send to', () => {
  it('shows only compatible destinations and keeps unsupported selections inert', () => {
    expect(destinations({})).toEqual([]);
    expect(destinations({ markdown: true })).toEqual(['document']);
    expect(destinations({ text: true })).toEqual(['note', 'document']);
    expect(destinations({ place: true })).toEqual(['note', 'reminder']);
    expect(destinations({ table: true, linked: true, letters: true, api: true })).toEqual([
      'note',
      'document',
      'linked',
      'letters',
      'api',
    ]);
    expect(destinations({ records: true })).toEqual(['spreadsheet']);
  });
  it('limits static transfers to small rectangular text tables without changing identifiers', () => {
    const rows = [
      ['Product', 'Count'],
      ['000102', '3'],
    ];
    expect(checkedTable(rows)).toEqual(rows);
    expect(checkedTable([['A'], ['B', 'C']])).toBeUndefined();
    expect(checkedTable([])).toBeUndefined();
    expect(checkedTable(Array.from({ length: 101 }, () => ['x']))).toBeUndefined();
    expect(checkedTable([Array(17).fill('wide')])).toBeUndefined();
    expect(checkedTable(Array.from({ length: 100 }, () => Array(12).fill('x')))).toBeUndefined();
    expect(checkedTable([['x'.repeat(1 << 20)]])).toBeUndefined();
  });
  it('escapes Markdown table cells and handles a one-row selection without losing data', () => {
    expect(
      tableText([
        ['Name', 'ID'],
        ['A|B', '0002'],
      ]),
    ).toBe('| Name | ID |\n| --- | --- |\n| A\\|B | 0002 |');
    expect(tableText([['Line\nbreak']])).toBe('| Line break |\n| --- |');
    expect(tableText([['![x](photo.png)']])).not.toContain('![x](');
  });
  it('limits chart pictures to small embedded PNG files', () => {
    expect(picturePayload('https://example.invalid')).toBeUndefined();
    expect(picturePayload('data:image/svg+xml;base64,dGVzdA==')).toBeUndefined();
    expect(picturePayload('data:image/png;base64,dGVzdA==')).toBeUndefined();
    expect(picturePayload('data:image/png;base64,iVBORw0KGgo=')).toBeDefined();
  });
});

import { afterEach, onTestFinished, vi } from 'vitest';
import { mount, flushPromises, enableAutoUnmount } from '@vue/test-utils';
import { activeId, openReviewedTable, reviewedTables, tabs } from '@/lib/store';
import { tableToDataStudio } from '@/lib/devtools/transfers';
import { incoming } from '@/words/inbox';
import { sent, takeBack, tooLarge } from '@/lib/sendTo/handOff';
import { apiInput, arrivals, goBack, rememberOrigin, returns, toWord, waiting } from '@/lib/sendTo/route';
import BackToSource from '@/components/work/BackToSource.vue';
import SendTo from '@/components/work/SendTo.vue';
import * as bridge from '@/lib/bridge';
import { DEV_TOOLS } from '@/lib/devtools/catalogue';
enableAutoUnmount(afterEach);
afterEach(() => {
  tabs.splice(1);
  activeId.value = 'home';
  incoming.clear();
  returns.clear();
  apiInput.value = waiting.value = undefined;
  sent.clear();
  arrivals.clear();
  vi.restoreAllMocks();
});
const sourceFile = { name: 'Tickets.csv', handle: 'opaque', revision: 'rev', bytes: 12, error: null, info: null };
function originate() {
  tabs.push({ id: 's', kind: 'tool', title: 'Tickets.csv', tool: 'data-studio', files: [sourceFile] });
  activeId.value = 's';
}
it('returns through a reviewed table even if the intermediate tab has closed', async () => {
  originate();
  const back = mount(BackToSource);
  openReviewedTable(tableToDataStudio({ columns: ['ID'], rows: [['00123']] }, false));
  const intermediate = activeId.value;
  reviewedTables.delete(intermediate);
  toWord({ name: 'Review', rows: [['00123']] });
  rememberOrigin({ id: intermediate });
  tabs.splice(
    tabs.findIndex((tab) => tab.id === intermediate),
    1,
  );
  await flushPromises();
  expect(back.get('button').attributes('aria-label')).toBe('Back to Tickets.csv');
  await back.get('button').trigger('click');
  expect(activeId.value).toBe('s');
  expect(back.find('button').exists()).toBe(false);
});
it('keeps the original return journey when a later transfer reuses the middle tab', async () => {
  originate();
  const back = mount(BackToSource);
  toWord({ name: 'First report', rows: [['00123']] });
  const middle = activeId.value;
  rememberOrigin({ id: 's' });
  toWord({ name: 'Final report', rows: [['00123']] });
  const last = activeId.value;
  rememberOrigin({ id: middle });
  toWord({ name: 'Unrelated', rows: [['00999']] });
  rememberOrigin({ id: activeId.value }, middle);
  activeId.value = last;
  await flushPromises();
  await back.get('button').trigger('click');
  expect(activeId.value).toBe(middle);
  await back.get('button').trigger('click');
  expect(activeId.value).toBe('s');
  back.unmount();
});
async function sendSelection(literalText: () => string, destination: string) {
  originate();
  const view = mount(SendTo, {
    props: { title: 'Selection', literalText },
    global: { stubs: { teleport: true } },
  });
  await view.get('button[aria-label="Send to"]').trigger('click');
  await view
    .findAll('button')
    .find((b) => b.text().startsWith(destination))!
    .trigger('click');
  await flushPromises();
  return view;
}
it('checks escaped UTF-8 bytes before adding text to a note', () => {
  expect(literalNote('==mark== $x$ &copy;')).toBe('\\=\\=mark\\=\\= \\$x\\$ \\&copy;');
  expect(literalNote('한'.repeat(700_000))).toBeUndefined();
  expect(literalNote('\n'.repeat(2_097_153))).toBeUndefined();
});
it('keeps literal markup, tabs and empty paragraphs in the document copy of a selection', async () => {
  const lines = ['', '  order_id\t[link](item)  ', '# Title', '', '', '**bold**', '- list', 'a\\b', ''];
  await sendSelection(() => lines.join('\r\n'), 'Document Studio');
  expect(incoming.get(activeId.value)).toEqual({
    name: 'Selection',
    blocks: lines.map((text) => ({ text, locked: false })),
  });
});
it('escapes only the captured words when adding literal text to a note', async () => {
  const saved: string[] = [];
  vi.spyOn(bridge, 'call').mockImplementation(async (_, args) => {
    const { ask } = args as { ask: { act: string; note: { text: string } } };
    if (ask.act === 'list') return { notes: [], deleted: [] } as never;
    if (ask.act === 'save') {
      saved.push(ask.note.text);
      return { ...ask.note, id: 'new', revision: 'r' } as never;
    }
    throw Error();
  });
  let text = '  order_id\r\n# Title\n\n\n[image](item)\n';
  const view = await sendSelection(() => text, 'Notes & Reminders');
  text = 'Different selection';
  await view.get('form').trigger('submit');
  await flushPromises();
  expect(saved).toEqual(['  order\\_id\n\\# Title\n\n\n\\[image\\](item)\n']);
});
it('refuses oversized selections instead of opening a partial document', async () => {
  const view = await sendSelection(() => 'row\n'.repeat(10_000), 'Document Studio');
  expect(view.get('[role="alert"]').text()).toContain('shorter passage');
  expect(activeId.value).toBe('s');
  expect(incoming.size).toBe(0);
});
it('preserves selected values, uses a fresh Word tab, and returns to the original tab', async () => {
  originate();
  const w = mount(SendTo, {
    props: { file: sourceFile, cells: 'B7:C7', rows: () => [['000101', '6']] },
    attachTo: document.body,
    global: { stubs: { teleport: true } },
  });
  await w.get('button[aria-label="Send to"]').trigger('click');
  await w
    .findAll('button')
    .find((b) => b.text().startsWith('Document Studio'))!
    .trigger('click');
  await flushPromises();
  expect(incoming.get(activeId.value)).toEqual({ name: 'Tickets.csv, B7:C7', rows: [['000101', '6']] });
  expect(tabs.at(-1)).toMatchObject({ kind: 'tool', tool: 'document-studio' });
  goBack();
  expect(activeId.value).toBe('s');
  expect(returns.size).toBe(0);
});
it('leaves other tabs alone when a delayed selection finishes after switching away', async () => {
  originate();
  let resolve!: (value: string[][]) => void;
  const rows = new Promise<string[][]>((accept) => (resolve = accept));
  const w = mount(SendTo, {
    props: { file: sourceFile, cells: 'B7:C7', rows: () => rows },
    global: { stubs: { teleport: true } },
  });
  await w.get('button[aria-label="Send to"]').trigger('click');
  await w
    .findAll('button')
    .find((b) => b.text().startsWith('Document Studio'))!
    .trigger('click');
  activeId.value = 'home';
  resolve([['draft', 'pending']]);
  await flushPromises();
  expect(activeId.value).toBe('home');
  expect(incoming.size).toBe(0);
  expect(returns.size).toBe(0);
});

it('stores only a link identifier and selected cells when a table is refreshable', async () => {
  originate();
  const call = vi.spyOn(bridge, 'call').mockImplementation((async (name: string, args: any) => {
    if (name === 'linkFile') return 'c'.repeat(32);
    if (args.kind === 'table.link') return { rows: [['000127', '42']] };
    throw Error();
  }) as typeof bridge.call);
  const w = mount(SendTo, {
    props: { file: sourceFile, cells: 'A2:B2', canLinkTable: true },
    global: { stubs: { teleport: true } },
  });
  await w.get('button[aria-label="Send to"]').trigger('click');
  expect(call).not.toHaveBeenCalled();
  await w
    .findAll('button')
    .find((b) => b.text().includes('refreshable'))!
    .trigger('click');
  await flushPromises();
  const received = incoming.get(activeId.value);
  expect(received?.place).toMatchObject({ cells: 'A2:B2', id: 'c'.repeat(32), table: [['000127', '42']] });
  expect(JSON.stringify(received)).not.toContain('opaque');
});
it('does not offer API Studio while the application has none', async () => {
  const tools = DEV_TOOLS as unknown as { id: string }[];
  const index = tools.findIndex((tool) => tool.id === 'api');
  if (index >= 0) {
    const [api] = tools.splice(index, 1);
    onTestFinished(() => void tools.splice(index, 0, api!));
  }
  originate();
  const w = mount(SendTo, { props: { file: sourceFile, cells: 'A2:B2' }, global: { stubs: { teleport: true } } });
  await w.get('button[aria-label="Send to"]').trigger('click');
  const offered = w.findAll('button').map((b) => b.text());
  expect(offered.some((t) => t.startsWith('Reminder'))).toBe(true);
  expect(offered.some((t) => t.startsWith('API Studio'))).toBe(false);
});
it('asks which saved rows to use and passes only their physical numbers in view order', async () => {
  originate();
  const scope = { selected: 1, visible: 2, all: 5, read: async () => [6, 3] };
  const w = mount(SendTo, { props: { file: sourceFile, cells: 'A6:B6', scope }, global: { stubs: { teleport: true } } });
  await w.get('button[aria-label="Send to"]').trigger('click');
  const click = async (label: string) =>
    w
      .findAll('button')
      .find((b) => b.text().startsWith(label))!
      .trigger('click');
  await click('Letters from a list');
  expect(activeId.value).toBe('s');
  expect(w.text()).toContain('Selected rows (1)');
  expect(w.text()).toContain('All saved rows (5)');
  await click('Visible rows (2)');
  await flushPromises();
  expect(incoming.get(activeId.value)?.letterScope?.rows).toEqual([6, 3]);
});
it('never falls back to all rows when a filtered view changes during transfer', async () => {
  originate();
  let resolve!: (rows: number[]) => void;
  const pending = new Promise<number[]>((done) => (resolve = done));
  const scope = { selected: 1, visible: 2, all: 5, read: () => pending };
  const w = mount(SendTo, { props: { file: sourceFile, cells: 'B2', scope }, global: { stubs: { teleport: true } } });
  await w.get('button[aria-label="Send to"]').trigger('click');
  await w
    .findAll('button')
    .find((b) => b.text().startsWith('API Studio'))!
    .trigger('click');
  await w
    .findAll('button')
    .find((b) => b.text().startsWith('Visible rows'))!
    .trigger('click');
  await w.setProps({ scope: { ...scope, dirty: true } });
  resolve([2, 3]);
  await flushPromises();
  expect(activeId.value).toBe('s');
  expect(apiInput.value).toBeUndefined();
  expect(w.text()).toContain('Save');
});
it('offers a sheet as runner input without issuing any network or native request', async () => {
  expect(DEV_TOOLS.some((tool) => tool.id === 'api')).toBe(true);
  originate();
  const call = vi.spyOn(bridge, 'call');
  const w = mount(SendTo, { props: { file: sourceFile, cells: 'A2:B2' }, global: { stubs: { teleport: true } } });
  await w.get('button[aria-label="Send to"]').trigger('click');
  await w
    .findAll('button')
    .find((b) => b.text().startsWith('API Studio'))!
    .trigger('click');
  expect(apiInput.value?.file.handle).toBe('opaque');
  expect(call).not.toHaveBeenCalled();
  expect(tabs.at(-1)).toMatchObject({ tool: 'developer-tools', values: { utility: 'api' } });
  activeId.value = 's';
  rememberOrigin({ id: tabs.at(-1)!.id });
  expect(returns.size).toBe(0);
});

import { decodeLink, label } from '@/notes/links/place';
import { openLinked } from '@/notes/jump';
import { apiLink } from '@/lib/sendTo/route';
it('uses a CSV file name once in table labels while retaining real sheet names', () => {
  expect(label({ name: 'Visits.csv', sheet: 'Visits.csv', cells: 'A1:B3' })).toBe('Visits.csv, A1:B3');
  expect(label({ name: 'Visits.xlsx', sheet: 'Tickets', cells: 'A1:B3' })).toBe('Visits.xlsx, Tickets, A1:B3');
});
it('opens a numbered request on explicit action without putting a URL or credentials in the note', async () => {
  originate();
  const link = { version: 1, key: crypto.randomUUID(), id: 'a'.repeat(32), name: 'Example.api.json', request: 2 };
  const read = (patch = {}) => decodeLink(JSON.stringify({ ...link, ...patch }));
  expect(label(read()!)).toBe('Example.api.json, request 2');
  for (const patch of [
    { request: 0 },
    { request: -1 },
    { request: 0.5 },
    { name: 'list.csv' },
    { cells: 'B7' },
    { page: 1 },
    { address: 'https://example.invalid' },
    { quote: 'secret' },
  ])
    expect(read(patch)).toBeUndefined();
  const call = vi.spyOn(bridge, 'call').mockResolvedValue({ ...sourceFile, name: link.name });
  await openLinked(read()!, 'note');
  expect(call.mock.calls).toEqual([['openPlace', { id: link.id }]]);
  expect(apiLink.value?.request).toBe(2);
  expect(apiLink.value?.file.name).toBe(link.name);
  apiLink.value = undefined;
});

const choose = async (w: ReturnType<typeof mount>, label: string) => {
  await w.get('button[aria-label="Send to"]').trigger('click');
  await w
    .findAll('button')
    .find((b) => b.text().startsWith(label))!
    .trigger('click');
  await flushPromises();
};
const global = { stubs: { teleport: true } };
it('measures every transfer against the room of its target', () => {
  const size = { rows: 101, columns: 2, bytes: 10 };
  expect(tooLarge({ target: 'document', shape: 'table', size })).toContain('101 rows and 2 columns');
  expect(tooLarge({ target: 'spreadsheet', shape: 'table', size })).toBeUndefined();
  expect(tooLarge({ target: 'letters', shape: 'file', size: { ...size, rows: 1001 } })).toContain('1,000 rows');
  expect(tooLarge({ target: 'api', shape: 'file', size: { ...size, rows: 1001 } })).toBeUndefined();
  expect(tooLarge({ target: 'note', shape: 'text', size: { ...size, bytes: 3 << 20 } })).toContain('2 MB');
  expect(tooLarge({ target: 'mock', shape: 'picture', size })).toBeDefined();
});
it('says before sending that the selected cells are too many, and sends nothing', async () => {
  originate();
  const rows = vi.fn(async () => undefined);
  const w = mount(SendTo, { props: { file: sourceFile, cells: 'A1:C200', rows }, global });
  await w.get('button[aria-label="Send to"]').trigger('click');
  const option = w.findAll('button').find((b) => b.text().startsWith('Document Studio'))!;
  expect(option.attributes('disabled')).toBeDefined();
  expect(option.text()).toContain('200 rows and 3 columns');
  expect(rows).not.toHaveBeenCalled();
});
it('takes a sent table back by closing its tab, and shows the source again', async () => {
  originate();
  const back = mount(BackToSource);
  const w = mount(SendTo, { props: { file: sourceFile, cells: 'A1:B1', rows: () => [['0004', '7']] }, global });
  await choose(w, 'Document Studio');
  const arrived = activeId.value;
  expect(sent.get(arrived)?.record).toMatchObject({
    target: 'document',
    shape: 'table',
    source: { name: 'Tickets.csv', revision: 'rev', cells: 'A1:B1' },
    size: { rows: 1, columns: 2, bytes: 5 },
  });
  await back.get('[aria-label="Undo sending Tickets.csv to Document Studio"]').trigger('click');
  await flushPromises();
  expect(tabs.some((t) => t.id === arrived)).toBe(false);
  expect(activeId.value).toBe('s');
  expect(sent.size).toBe(0);
});
it('takes only the added words and the link out of a note, and leaves a note alone that was changed since', async () => {
  type Note = { id: string; title: string; text: string; revision: string; links: string[] };
  const start = { id: 'n1', title: 'Shop', text: 'Mine', modified: 0, revision: 'r0', tags: [], pinned: false, links: ['other'] };
  let note: Note = { ...start },
    count = 0;
  vi.spyOn(bridge, 'call').mockImplementation(async (name, args) => {
    if (name === 'linkFile') return 'a'.repeat(32) as never;
    if (name !== 'notebook') return null as never;
    const { ask } = args as { ask: { act: string; note: Note } };
    if (ask.act === 'list') return { notes: [note], deleted: [] } as never;
    if (ask.act === 'save') note = { ...ask.note, revision: 'r' + ++count };
    return { ...note } as never;
  });
  const send = async () => {
    activeId.value = 's';
    const w = mount(SendTo, { props: { file: sourceFile, cells: 'B2', rows: () => [['*Call*']] }, global });
    await choose(w, 'Notes & Reminders');
    await w.get('select').setValue('n1');
    await w.get('form').trigger('submit');
    await flushPromises();
    w.unmount();
    return activeId.value;
  };
  originate();
  const first = await send();
  expect(note.text).toBe('Mine\n\n\\*Call\\*');
  expect(note.links).toHaveLength(2);
  await takeBack(first);
  expect(note).toMatchObject({ text: 'Mine', links: ['other'] });
  expect(activeId.value).toBe('s');
  await send();
  note = { ...note, text: note.text + ' and more' };
  await takeBack(activeId.value);
  expect(note.text).toContain('and more');
  expect(note.links).toHaveLength(2);
  expect(sent.size).toBe(1);
  // The same place again uses the link that the note has. That link is not taken away with the words.
  note = { ...note, text: 'Mine' };
  await takeBack(await send());
  expect(note.text).toContain('Call');
  expect(note.links).toHaveLength(2);
});
it('hands new rows to the sheet that asked for them, and changes nothing there by itself', async () => {
  originate();
  tabs.push({ id: 'api', kind: 'tool', title: 'API Studio', tool: 'developer-tools', files: [] });
  activeId.value = 'api';
  const records = () => tableToDataStudio({ columns: ['ID'], rows: [['00123']] }, false);
  const w = mount(SendTo, { props: { title: 'API response', records }, global });
  await w.get('button[aria-label="Send to"]').trigger('click');
  expect(w.text()).not.toContain('Update');
  waiting.value = { tab: 's', name: 'Tickets.csv' };
  await flushPromises();
  await w
    .findAll('button')
    .find((b) => b.text().startsWith('Update “Tickets.csv”'))!
    .trigger('click');
  await flushPromises();
  expect(activeId.value).toBe('s');
  expect(waiting.value).toBeUndefined();
  expect(arrivals.get('s')).toMatchObject({ from: 'API response', rows: [['ID'], ['00123']] });
  await takeBack('s');
  expect(arrivals.size).toBe(0);
  expect(activeId.value).toBe('api');
});
