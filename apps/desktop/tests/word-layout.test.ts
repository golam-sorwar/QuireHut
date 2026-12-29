import { words, write } from './word-hand';
import { flushPromises, mount } from '@vue/test-utils';
import { expect, it, vi } from 'vitest';
import WordReview from '@/words/WordReview.vue';
import { incoming } from '@/words/inbox';
import DocumentStudio from '@/views/DocumentStudio.vue';
import { unsaved, savers } from '@/lib/store';
import { emptyEdge, emptyLine, plainPaper } from '@/words/paper';
import { kernCss, lookCss } from '@/words/layout';
import type { Line } from '@/words/review';

const edge = (line: Partial<Line>) => ({ ...emptyEdge(), lines: [{ ...emptyLine(), ...line }] });
const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));
function setup() {
  call.mockReset().mockImplementation(async (op, args) => {
    if (op === 'pickSave') return { grant: 'grant' };
    if (args?.kind === 'words.pages') return { page: 1, count: 3, image: 'AA==', warnings: [] };
    if (args?.kind === 'words.read') return { revision: '', comments: true, blocks: [{ text: 'One', locked: false }] };
    return { warnings: [] };
  });
  const ui = mount(WordReview, { props: { id: 'words' } });
  return ui;
}
it('formats a heading, applies a page break, previews the current snapshot and keeps the Word copy dirty', async () => {
  const ui = setup();
  await flushPromises();
  await ui.get('[aria-label="Paragraph style"]').trigger('click');
  document.querySelector<HTMLElement>('.drop-panel [aria-label="Heading 2"]')!.click();
  await flushPromises();
  await ui.get('button[aria-label="Italic"]').trigger('click');
  await ui.get('[data-title=Insert]').trigger('click');
  await ui.get('button[aria-label="Page break before"]').trigger('click');
  await ui.get('button[aria-label="PDF preview"]').trigger('click');
  await flushPromises();
  expect(ui.text()).toContain('1 of 3');
  expect(unsaved.get('words')?.()).toBe(true);
  expect(await savers.get('words')?.()).toBe(true);
  expect(call).toHaveBeenCalledWith(
    'runTool',
    expect.objectContaining({
      kind: 'words.save',
      params: expect.objectContaining({
        blocks: [expect.objectContaining({ heading: 2, format: expect.objectContaining({ italic: true, pageBreak: true }) })],
      }),
    }),
  );
  ui.unmount();
});
it('renders a hand-off as a real table and keeps link identifiers out of Word saves', async () => {
  setup().unmount();
  const rows = [
    ['Participant', 'Code'],
    ['Jo', '0004'],
  ];
  incoming.set('table', {
    name: 'Class',
    rows,
    place: { name: 'Class.xlsx', key: 'local-only', id: 'local-id', cells: 'A1:B2', table: rows },
  });
  const ui = mount(DocumentStudio, { props: { id: 'table', files: [] } });
  await vi.waitFor(() => expect(ui.text()).toContain('0004'));
  expect(ui.find('table').exists()).toBe(true);
  expect(unsaved.get('table')?.()).toBe(true);
  expect(await savers.get('table')?.()).toBe(true);
  const args = call.mock.calls.find(([, q]) => q?.kind === 'words.save')?.[1];
  expect(args.params.blocks.some((b: { table?: { rows: string[][] } }) => b.table?.rows[1]?.[1] === '0004')).toBe(true);
  expect(JSON.stringify(args)).not.toContain('local-id');
  ui.unmount();
});
it('saves table edits as exact text, merges cells with both values and restores them on undo', async () => {
  const ui = setup();
  await flushPromises();
  await ui.get('[aria-label="Insert table"]').trigger('click');
  await ui.get('textarea[aria-label="Row 1, column 1"]').setValue('Left');
  await ui.get('textarea[aria-label="Row 1, column 2"]').setValue('0009');
  await ui
    .findAll('button')
    .find((b) => b.text() === 'Merge right')!
    .trigger('click');
  expect((ui.get('[aria-label="Row 1, column 1"]').element as HTMLTextAreaElement).value).toBe('Left\n0009');
  await ui.get('button[aria-label="Undo"]').trigger('click');
  expect((ui.get('[aria-label="Row 1, column 2"]').element as HTMLTextAreaElement).value).toBe('0009');
  expect(await savers.get('words')?.()).toBe(true);
  ui.unmount();
});
it('keeps 100 edits reversible in both directions', async () => {
  const ui = setup();
  await flushPromises();
  const edit = ui.get('[aria-label="Paragraph 1"]');
  for (let i = 0; i < 100; i++) await write(edit, 'বই · 日本語 · العربية · 中文 · ' + i);
  for (let i = 0; i < 100; i++) await ui.get('[aria-label="Undo"]').trigger('click');
  expect(words(edit)).toBe('One');
  for (let i = 0; i < 100; i++) await ui.get('[aria-label="Redo"]').trigger('click');
  expect(words(edit)).toBe('বই · 日本語 · العربية · 中文 · 99');
  ui.unmount();
});

it('applies new page settings as one undoable change shared by PDF preview and DOCX save', async () => {
  const ui = setup();
  await flushPromises();
  await ui.get('[data-title=File]').trigger('click');
  await ui.get('[aria-label="Page setup"]').trigger('click');
  await flushPromises();
  const dialog = document.querySelector('[role=dialog]')!;
  [...dialog.querySelectorAll<HTMLElement>('[role=radio]')].find((b) => b.textContent === 'Wide')!.click();
  dialog.querySelector<HTMLElement>('button[type=submit]')!.click();
  await flushPromises();
  expect(unsaved.get('words')?.()).toBe(true);
  await ui.get('button[aria-label="Undo"]').trigger('click');
  expect(unsaved.get('words')?.()).toBe(false);
  await ui.get('button[aria-label="Redo"]').trigger('click');
  await ui.get('button[aria-label="PDF preview"]').trigger('click');
  await flushPromises();
  expect(await savers.get('words')?.()).toBe(true);
  for (const kind of ['words.pages', 'words.save']) {
    expect(call).toHaveBeenCalledWith(
      'runTool',
      expect.objectContaining({
        kind,
        params: expect.objectContaining({
          blocks: [expect.objectContaining({ paper: expect.objectContaining({ width: 16838, height: 11906 }) })],
        }),
      }),
    );
  }
  ui.unmount();
});

it('renders document fonts, sizes, colours, spacing, header, footer, nested lists, links and styled tables in edit mode', async () => {
  call.mockReset().mockImplementation(async (_op, args) => {
    if (args?.kind === 'words.read')
      return {
        revision: 'rich',
        comments: true,
        setup: {
          ...plainPaper(),
          width: 12240,
          height: 15840,
          headers: { usual: edge({ left: [{ text: 'Annual Report' }] }) },
          footers: { usual: edge({ left: [{ text: 'Draft' }], right: [{ text: '1', field: 'page' }] }) },
        },
        styles: {
          page: { widthPt: 612, heightPt: 792, marginPt: [54, 54, 54, 54] },
          normal: { font: 'Calibri', sizePt: 11, color: '112233', lineHeight: '1.15' },
          blocks: [
            {
              para: { font: 'Georgia', sizePt: 18, bold: true, color: '2E75B6', spaceBeforePt: 12, spaceAfterPt: 6 },
              runs: {},
            },
            {
              para: { align: 'both', indentLeftPt: 18, indentFirstPt: 9, spaceAfterPt: 8 },
              runs: {
                10: { font: 'Calibri', sizePt: 11, color: '112233' },
                20: { bold: true, color: '1F4E79', sizePt: 14 },
                30: { italic: true, underline: true, highlight: 'FFFF00' },
              },
            },
            { para: {}, runs: {} },
            { para: {}, runs: {} },
            {
              table: {
                widths: [35, 65],
                cells: [
                  [
                    {
                      shading: 'E8EFFF',
                      borderTop: { widthPt: 0.75, color: '4472C4', style: 'solid' },
                      text: { bold: true, color: '1F4E79' },
                    },
                    { shading: 'E8EFFF', text: { bold: true } },
                  ],
                  [{ shading: 'F5F7FA' }, {}],
                ],
              },
            },
            {
              para: {},
              runs: {
                40: { color: '0563C1', underline: true },
              },
            },
          ],
        },
        blocks: [
          { source: 0, text: 'Project Summary', heading: 1, locked: false },
          {
            source: 1,
            text: 'Plain bold blue noted',
            locked: false,
            runs: [
              { text: 'Plain ', origin: 10 },
              { text: 'bold blue', origin: 20 },
              { text: ' noted', origin: 30 },
            ],
          },
          { source: 2, text: 'Level one', locked: false, list: { kind: 'bullet', level: 0 } },
          { source: 3, text: 'Level two', locked: false, list: { kind: 'bullet', level: 1 } },
          {
            source: 4,
            text: 'Item\tNotes\nAlpha\tBeta',
            locked: false,
            table: {
              original: true,
              header: true,
              rows: [
                ['Item', 'Notes'],
                ['Alpha', 'Beta'],
              ],
            },
          },
          {
            source: 5,
            text: 'QuireHut',
            locked: false,
            runs: [{ text: 'QuireHut', origin: 40, link: 'https://example.org/docs' }],
          },
        ],
      };
    return { warnings: [] };
  });
  const ui = mount(WordReview, { props: { id: 'rich-doc' } });
  await flushPromises();

  const paper = ui.get('article.paper-sheet');
  expect(ui.get('.sheet').attributes('style')).toMatch(/background(-color)?:\s*(#ffffff|rgb\(255,\s*255,\s*255\))/i);
  expect(paper.attributes('style')).toContain('Calibri');
  expect(ui.get('[aria-label=Header]').text()).toBe('Annual Report');
  expect(ui.get('[aria-label=Footer]').text()).toContain('Draft');

  const h1 = ui.get('[data-at="0"]');
  expect(h1.attributes('style')).toContain('Georgia');
  expect(h1.attributes('style')).toContain('18pt');
  expect(h1.attributes('style')).toContain('bold');

  const mixed = ui.get('[data-at="1"]');
  const spans = mixed.findAll('span');
  expect(spans[1]!.attributes('style')).toContain('14pt');
  expect(spans[1]!.attributes('style')).toContain('bold');
  expect(spans[2]!.attributes('style')).toContain('italic');
  expect(spans[2]!.attributes('style')).toMatch(/background-color:\s*(#ffff00|rgb\(255,\s*255,\s*0\))/i);

  const blockEls = ui.findAll('.block');
  expect(blockEls[1]!.attributes('style')).toContain('padding-bottom: 8pt');
  const lines = (i: number) => blockEls[i]!.get('[data-lines]').attributes('style');
  expect(lines(1)).toContain('text-indent: 9pt');
  expect(lines(2)).toContain('margin-inline-start: 1.6em');
  expect(lines(3)).toContain('margin-inline-start: 3.2em');

  const firstHeaderCell = ui.get('table th');
  expect(firstHeaderCell.attributes('style')).toMatch(/background-color:\s*(#e8efff|rgb\(232,\s*239,\s*255\))/i);
  expect(firstHeaderCell.attributes('style')).toContain('bold');

  const linkSpan = ui.get('[data-at="5"] span.linked');
  expect(linkSpan.attributes('title')).toBe('https://example.org/docs');
  ui.unmount();
});

it('moves pairs of letters together only from the size on that the file says', () => {
  expect(kernCss({ sizePt: 11 }).fontKerning).toBe('none');
  expect(kernCss({ kernPt: 14, sizePt: 11 }).fontKerning).toBe('none');
  expect(kernCss({ kernPt: 14, sizePt: 14 }).fontKerning).toBe('normal');
  expect(kernCss({ kernPt: 1 }).fontKerning).toBe('normal');
  expect(lookCss({ spacingPt: 1.5 }).letterSpacing).toBe('1.5pt');
});

it('shows the fonts of LibreOffice in letters as wide as those of the PDF', () => {
  expect(lookCss({ font: 'Liberation Sans' }).fontFamily).toMatch(/^"Liberation Sans", "Arial"/);
  expect(lookCss({ font: 'liberation serif' }).fontFamily).toMatch(/^"Liberation Serif", "Times New Roman"/);
  expect(lookCss({ font: 'Liberation Mono' }).fontFamily).toMatch(/^"Liberation Mono", "Courier New"/);
});
