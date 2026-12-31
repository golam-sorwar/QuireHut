import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { savers } from '@/lib/store';
import { copyReport } from '@/words/copied';
import { beside } from '@/words/fields';
import { LOOKS, refill } from '@/words/older';
import { emptyEdge, emptyLine, plainPaper } from '@/words/paper';
import { restyled, styleNow, toAppearance } from '@/words/restyle';
import { portable } from '@/words/shelf';
import WordReview from '@/words/WordReview.vue';
import type { Block, Edge, Review } from '@/words/review';

const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));
enableAutoUnmount(afterEach);
beforeEach(() => localStorage.clear());
const line = (text: string, more: Partial<Block> = {}): Block => ({ text, locked: false, ...more });
const about = {
  title: 'Plan',
  subject: '',
  author: 'Made Up',
  keywords: '',
  category: '',
  remarks: '',
  changedBy: 'Someone Else',
  company: 'Example Ltd',
  manager: '',
  custom: 2,
};

async function open(doc: Partial<Review> & { blocks: Block[] }, copy = doc) {
  const items: unknown[] = [];
  call.mockReset().mockImplementation(async (op, args) => {
    if (op === 'pickSave') return { grant: 'copy', name: 'Copy.docx' };
    if (args?.kind === 'words.draft') {
      const { act, ...rest } = args.params;
      if (act === 'keep') items.push({ id: String(items.length), ...rest });
      if (act === 'saved') return { handle: 'copy', name: 'Copy.docx' };
      return ['keep', 'shelf'].includes(act) ? [...items] : null;
    }
    if (args?.kind === 'words.read') return { revision: 'start', comments: true, ...(args.handles[0] === 'copy' ? copy : doc) };
    return { warnings: [] };
  });
  const ui = mount(WordReview, {
    props: { id: 'reuse', file: { handle: 'doc', name: 'Plan.docx', revision: 'r' } as never },
    attachTo: document.body,
    global: { stubs: { teleport: true } },
  });
  await flushPromises();
  const menu = async (title: string, item: string) => {
    await ui.get(`[data-title=${title}]`).trigger('click');
    await ui.get(`[aria-label="${item}"]`).trigger('click');
    await flushPromises();
    return ui.get('[role=dialog]');
  };
  const saved = async () => {
    await savers.get('reuse')?.();
    await flushPromises();
    return call.mock.calls.filter(([, args]) => args?.kind === 'words.save').at(-1)![1].params.blocks as Block[];
  };
  return { ui, menu, saved, items };
}

it('changes the details of a file, clears the personal ones and sends them only with the copy', async () => {
  const { ui, menu, saved } = await open({ blocks: [line('Text')], about });
  let dialog = await menu('File', 'Document details');
  const field = (name: string) =>
    dialog
      .findAll('label')
      .find((l) => l.text().startsWith(name))!
      .get('input');
  expect((field('Author').element as HTMLInputElement).value).toBe('Made Up');
  await field('Title').setValue('New plan');
  await dialog.get('form').trigger('submit');
  dialog = await menu('File', 'Check before sharing');
  expect(dialog.text()).toContain('Personal details in the file: 5');
  expect(dialog.text()).toContain('Example Ltd');
  await dialog
    .findAll('button')
    .find((b) => b.text() === 'Clear them')!
    .trigger('click');
  expect((await saved())[0]!.about).toEqual({
    ...about,
    title: 'New plan',
    author: '',
    changedBy: '',
    company: '',
    custom: 0,
  });
  ui.unmount();
});

it('reads a saved copy back and names what is not in it', async () => {
  const blocks = [line('Kept'), line('Gone'), line('x', { table: { rows: [['x']], header: false } })];
  const { ui, menu } = await open({ blocks, about }, { blocks: [blocks[0]!, blocks[2]!], about: { ...about, author: '' } });
  await ui
    .findAll('button')
    .find((b) => b.text() === 'Heading' || b.text() === 'Save copy')!
    .trigger('click');
  await flushPromises();
  const dialog = await menu('File', 'Check the saved copy');
  expect(dialog.text()).toContain('Not found in the copy: “Gone”');
  expect(dialog.text()).toContain('1 table');
  expect(dialog.text()).toContain('Author removed');
  await dialog
    .findAll('button')
    .find((b) => b.text() === 'Close')!
    .trigger('click');
  expect(call).toHaveBeenCalledWith('forget', { handles: ['copy'] });
});

it('finds nothing missing when the copy is the same', () => {
  const blocks = [line('One'), line('One'), line('Two\nlines')];
  const doc = { blocks, revision: '', comments: true };
  expect(copyReport(blocks, doc, doc)).toMatchObject({ left: [], changed: [] });
  expect(copyReport(blocks, { ...doc, blocks: blocks.slice(1) }).left).toHaveLength(2);
});

it('names a lost note, link, header, comment, order or picture setting, also when other things of its kind are there', () => {
  const picture = { data: 'AA', description: 'Roof', width: 200, align: 'left' };
  const paper = plainPaper();
  paper.headers = { usual: { ...emptyEdge(), lines: [{ ...emptyLine(), left: [{ text: 'Club' }] }] } };
  // The logo of the header comes back in another form.
  const logo = (field: string) => ({ text: 'Picture', field, ...(field === 'picture' ? { picture: { ...picture } } : {}) });
  const footer = (field: string) => {
    const pages = plainPaper();
    pages.headers = paper.headers;
    pages.footers = { usual: { ...emptyEdge(), lines: [{ ...emptyLine(), left: [logo(field)] }] } };
    return pages;
  };
  paper.footers = footer('picture').footers;
  const sent = [
    line('One', { paper, runs: [{ text: 'One', footnote: 'Source' }] }),
    line('Two', { runs: [{ text: 'Two', link: 'https://example.com/' }] }),
    line('Three', { comment: 'New note' }),
    line('', { picture }),
  ];
  const read = (change: Partial<Review> = {}, blocks: Block[] = sent) => {
    const setup = blocks[0]!.paper ?? paper;
    const notes = [
      { author: '', index: 0, text: 'Old note' },
      { author: '', index: 2, text: 'New note' },
    ];
    return copyReport(sent, { revision: '', comments: true, setup, notes, blocks, ...change });
  };
  const without = (i: number, more: Partial<Block>) => sent.map((b, j) => (i === j ? { ...b, ...more } : b));
  expect(read().left).toEqual([]);
  expect(read({}, without(0, { paper: footer('kept') })).left).toEqual([]);
  expect(read({}, without(0, { runs: [{ text: 'One' }] })).left).toEqual(['Not found in the copy: the footnote “Source”']);
  expect(read({}, without(1, { runs: [{ text: 'Two' }] })).left).toEqual([
    'Not found in the copy: the link to “https://example.com/”',
  ]);
  expect(read({}, without(0, { paper: plainPaper() })).left).toEqual([
    'Not found in the copy: the header or footer “Club”',
    'Not found in the copy: the header or footer “{picture}”',
  ]);
  expect(read({ notes: [{ author: '', index: 0, text: 'Old note' }] }).left).toEqual([
    'Not found in the copy: the comment “New note”',
  ]);
  expect(read({}, [sent[0]!, sent[2]!, sent[1]!, sent[3]!]).left).toEqual([expect.stringContaining('order')]);
  expect(read({}, without(3, { picture: { ...picture, description: '' } })).left).toEqual([
    '1 picture has another size, place or description than on the screen',
  ]);
  // A picture that is too large to be shown is not a lost one.
  const large = { styles: { blocks: [null, null, null, { unseen: 'room' as const }] } };
  expect(read(large, without(3, { picture: undefined as never, locked: true })).left).toEqual([]);
});

it('never says that nothing differs after a move, a new look or another place of a picture', () => {
  const picture = { data: 'AA', description: 'Roof', width: 200, align: 'left', original: true };
  const blocks = [line('One', { source: 0 }), line('Two', { source: 1 }), line('', { source: 2, picture })];
  const doc = { blocks, revision: '', comments: true };
  const changed = (next: Block[]) =>
    copyReport(next, { ...doc, blocks: next.map((b, source) => ({ ...b, source })) }, doc).changed;
  expect(changed(blocks)).toEqual([]);
  expect(changed([blocks[1]!, blocks[0]!, blocks[2]!])).toEqual(['The order of the paragraphs']);
  expect(changed([{ ...blocks[0]!, format: { bold: true } }, blocks[1]!, blocks[2]!])).toEqual([
    '1 paragraph has the same words with other formatting, links or notes',
  ]);
  expect(changed([blocks[0]!, blocks[1]!, { ...blocks[2]!, picture: { ...picture, align: 'right' } }])).toEqual([
    '1 picture has another size, place or description',
  ]);
  expect(copyReport(blocks, doc).changed).toEqual([expect.stringContaining('new document')]);
});

it('keeps a size with half a point in a template and in a style', () => {
  expect(toAppearance({ sizePt: 10.5 })).toEqual({ size: 10.5 });
  const blocks = [line('Body', { source: 0, runs: [{ text: 'Body', origin: 5, format: { size: 10 } }] })];
  const looks = { of: (b: Block) => ({ para: { sizePt: 11 }, ...(b.source === 0 ? { runs: { 5: { sizePt: 10.5 } } } : {}) }) };
  const saved = portable(blocks, 'text', undefined, looks, false);
  expect(saved.blocks[0]!.runs![0]!.format).toEqual({ size: 10.5 });
});

it('says why a style cannot be changed and why a picture is not shown', async () => {
  const styles = {
    normal: { sizePt: 11 },
    fixed: [1],
    blocks: [null, { unseen: 'room' as const }, { unseen: 'kind' as const }],
  };
  const blocks = [line('Text', { source: 0 }), line('', { source: 1, locked: true }), line('', { source: 2, locked: true })];
  const { ui, menu } = await open({ blocks, styles });
  expect(ui.text()).toContain('all pictures together are too large');
  expect(ui.text()).toContain('of a kind that cannot be shown here');
  const dialog = await menu('Format', 'Change styles');
  const options = dialog.get('[aria-label="Style to change"]').findAll('option');
  expect(options.map((o) => (o.element as HTMLOptionElement).disabled)).toEqual([false, true, ...Array(5).fill(false)]);
  expect(dialog.text()).toContain('Some styles of this document cannot be changed here');
  ui.unmount();
});

it('saves a template without anything of its file and says what could not go along', async () => {
  const paper = plainPaper();
  paper.origin = 0;
  paper.headers = {
    usual: { ...emptyEdge(), part: 'word/header1.xml', lines: [{ ...emptyLine(), left: [{ text: 'Club', origin: 9 }] }] },
  };
  paper.footers = { usual: { ...emptyEdge(), kept: true, shown: 'Drawn' } };
  const blocks: Block[] = [
    { ...line('Title', { heading: 1, source: 0, origin: 4 }), paper },
    line('Body', { source: 1, comment: 'Private note', author: 'Made Up', runs: [{ text: 'Body', origin: 5 }] }),
    line('', { source: 2, locked: true }),
    line('Secret', { source: 3, locked: true, hidden: true }),
    line('', { source: 4, picture: { data: 'png', description: 'Logo', width: 900, wrap: 'kept', original: true } }),
    line('a', { source: 5, locked: true, table: { rows: [['a']], header: false, original: true } }),
  ];
  const styles = { normal: { font: 'Georgia', sizePt: 12 }, headings: { 1: { font: 'Georgia', sizePt: 24, color: '1F3763' } } };
  const { menu, items } = await open({ blocks, setup: paper, styles, about });
  const dialog = await menu('File', 'Save as template');
  for (const words of [
    'protected part is left out',
    'hidden paragraph',
    'smaller copy',
    'loses its own design',
    'header or footer',
    'Comments',
  ])
    expect(dialog.text()).toContain(words);
  await dialog.get('form').trigger('submit');
  await flushPromises();
  const [kept] = items as { name: string; kind: string; blocks: Block[] }[];
  expect(kept).toMatchObject({ name: 'Plan', kind: 'template' });
  expect(JSON.stringify(kept)).not.toMatch(/source|origin|header1|Secret|Private note|Made Up|Example Ltd/);
  expect(kept!.blocks.map((b) => b.text)).toEqual(['Title', 'Body', '', 'a']);
  expect(kept!.blocks[0]).toMatchObject({
    heading: 1,
    paper: { headers: { usual: { lines: [{ left: [{ text: 'Club' }] }] } }, footers: {} },
    styling: { 0: { font: 'Georgia', size: 12 }, 1: { size: 24, color: '1F3763' } },
  });
  expect(kept!.blocks[2]!.picture).toEqual({ data: 'png', description: 'Logo', width: 600 });
});

it('keeps the look of a named style that a new document does not have', () => {
  const looks = {
    of: (b: Block) => ({
      para: b.source === 0 ? { font: 'Georgia', sizePt: 28, align: 'center' } : { font: 'Georgia', sizePt: 11 },
    }),
  };
  const { blocks } = portable([line('Cover', { source: 0 })], 'text', undefined, looks, true);
  expect(blocks).toEqual([line('Cover', { format: { size: 28, align: 'center' } })]);
});

it('fills a field in tables, notes and headers too, and leaves protected places as they are', () => {
  const setup = plainPaper();
  const edge = (left: string[], more: Partial<Edge> = {}): Edge => ({
    ...emptyEdge(),
    lines: [{ ...emptyLine(), left: left.map((text) => ({ text })) }],
    ...more,
  });
  setup.headers = { usual: edge(['For [[Cl', 'ient]]']), first: { ...emptyEdge(), kept: true, shown: '[[Client]]' } };
  const blocks = [
    line('[[Client]]'),
    line('[[Client]]\t2', { table: { rows: [['[[Client]]', '2']], header: false } }),
    line('Note', { runs: [{ text: 'Note', footnote: 'See [[Client]]' }] }),
    line('[[Client]]', { locked: true, table: { rows: [['[[Client]]']], header: false } }),
  ];
  const plan = beside(blocks, setup, '[[Client]]', 'Lee', false);
  expect(plan).toMatchObject({ tables: 1, notes: 1, edges: 1, readOnly: 2, changes: 3, problem: '' });
  const next = plan.fill(blocks);
  expect(next[1]).toMatchObject({ text: 'Lee\t2', table: { rows: [['Lee', '2']] } });
  expect(next[2]!.runs![0]!.footnote).toBe('See Lee');
  expect(next[3]).toBe(blocks[3]);
  expect(next[0]!.paper!.headers.usual!.lines[0]!.left.map((p) => p.text).join('')).toBe('For Lee');
  expect(next[0]!.paper!.headers.first).toBe(setup.headers.first);
  const suggested = beside(blocks, setup, '[[Client]]', 'Lee', true);
  expect(suggested).toMatchObject({ changes: 0, readOnly: 5 });
  expect(suggested.fill(blocks)).toBe(blocks);
});

it('changes a style once, also for a heading that had its look beside its words', () => {
  const blocks = [line('A', { heading: 1, format: { bold: true, size: 20 } }), line('B', { format: { color: 'AA0000' } })];
  expect(styleNow(blocks, undefined, 1)).toEqual({ bold: true, size: 20 });
  const next = restyled(blocks, { 1: { bold: true, size: 28 } }, undefined);
  expect(next[0]).toMatchObject({ format: {}, styling: { 1: { bold: true, size: 28 } } });
  expect(next[1]).toBe(blocks[1]);
  expect(restyled(next, { 1: { color: '112233' } }, undefined)[0]!.styling).toEqual({
    1: { bold: true, size: 28, color: '112233' },
  });
});

it('gives a picture of the file back to an unsaved copy from before pictures could be changed', () => {
  const picture = { data: 'png', description: '', width: 90, original: true };
  const file = [line('One', { source: 0 }), line('', { source: 1, picture }), line('Two', { source: 2 })];
  const old = [line('One more', { source: 0 }), line('', { source: 1, locked: true }), line('Two', { source: 2 })];
  expect(refill(old, file, LOOKS - 1)).toEqual([line('One more', { source: 0 }), file[1], file[2]]);
});
