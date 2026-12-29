import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { basename, join } from 'node:path';

/** Pages, margins and indents while writing are those of the saved PDF, also in a long document. */
export default async function documentRealPages({ home, out, post, answer, view, shot, page, menu }) {
  const make = (path, count, seed) =>
    execFileSync('python3', [
      '-I',
      '-c',
      [
        'import sys, random',
        'from docx import Document',
        'from docx.shared import Pt',
        'doc=Document(); r=random.Random(int(sys.argv[3])); n=int(sys.argv[2])',
        'doc.styles["Normal"].font.name="Liberation Sans"',
        'words="river stone garden window letter morning paper bridge yellow small".split()',
        'for i in range(n):',
        '  p=doc.add_paragraph(f"No{i} "+" ".join(r.choice(words) for _ in range(r.randint(3,160))))',
        '  p.paragraph_format.space_after=Pt(r.choice([0,6,8,14]))',
        '  if r.random()<.1: p.paragraph_format.keep_with_next=True',
        '  if r.random()<.1: p.paragraph_format.keep_together=True',
        '  if r.random()<.04: p.paragraph_format.page_break_before=True',
        '  if r.random()<.1: p.paragraph_format.left_indent=Pt(36); p.paragraph_format.first_line_indent=Pt(-18)',
        'doc.save(sys.argv[1])',
      ].join('\n'),
      path,
      String(count),
      String(seed),
    ]);
  const editor = () => view().getByRole('region', { name: 'Word copy' });
  const pageText = () => editor().getByText(/^\s*Page \d+ of \d+\s*$/);
  const open = async (path) => {
    await post('/open', [path]);
    // The tab before it is still there for a moment.
    await view().getByRole('heading', { name: basename(path) }).waitFor();
    await editor().getByLabel('Paragraph 1', { exact: true }).waitFor();
    await editor().locator('.flow .sheet').nth(1).waitFor();
    await pageText().waitFor();
  };
  /** The first paragraph that begins on each page. */
  const onScreen = () =>
    editor().evaluate((el) => {
      const flow = el.querySelector('.flow'),
        sheets = [...flow.querySelectorAll('.sheet')],
        top = flow.getBoundingClientRect().top,
        // All sheets are the same distance apart. The one with the number 1 is drawn at the start.
        step = parseFloat(sheets[1].style.top) - parseFloat(sheets[0].style.top),
        scale = flow.getBoundingClientRect().height / flow.offsetHeight,
        // A page can also hold only the middle of a paragraph.
        first = Array(Math.round(flow.offsetHeight / step)).fill('');
      for (const p of flow.querySelectorAll('.para')) {
        const line = p.firstElementChild.getClientRects()[0];
        const n = Math.floor((line.top - top) / scale / step);
        first[n] ||= /^No\d+/.exec(p.textContent)[0];
      }
      return first;
    });
  for (const seed of [10, 14, 16]) {
    const source = join(home, `Long${seed}.docx`),
      pdf = join(out, `Long${seed}.pdf`);
    make(source, 60, seed);
    await open(source);
    const screen = await onScreen();
    await answer(pdf);
    await editor().getByRole('button', { name: 'Save as PDF', exact: true }).click();
    await editor().getByText(/Exported PDF/).waitFor({ timeout: 60000 });
    const saved = execFileSync('pdftotext', [pdf, '-'], { encoding: 'utf8' })
      .split('\f')
      .slice(0, -1)
      .map((text) => /\bNo\d+/.exec(text)?.[0] ?? '');
    assert.deepEqual(screen, saved, 'seed ' + seed);
    await editor().getByLabel('Zoom', { exact: true }).selectOption('80');
    await page.waitForTimeout(300);
    assert.deepEqual(await onScreen(), saved, 'seed ' + seed + ' at 80%');
    await editor().getByLabel('Zoom', { exact: true }).selectOption('100');
  }

  // The ruler shows and changes what the paragraph and the pages say.
  const mark = (name) => editor().getByRole('slider', { name, exact: true });
  await editor().getByLabel('Edit paragraph 2', { exact: true }).click();
  const before = await mark('Left indent').getAttribute('aria-valuenow');
  await mark('Left indent').press('ArrowRight');
  assert.notEqual(await mark('Left indent').getAttribute('aria-valuenow'), before);
  const box = await mark('Right margin').boundingBox(),
    paper = async () => (await editor().locator('.para').first().boundingBox()).width;
  const wide = await paper();
  await page.mouse.move(box.x + 5, box.y + 8);
  await page.mouse.down();
  await page.mouse.move(box.x - 95, box.y + 8, { steps: 3 });
  assert.equal(await paper(), wide, 'the pages change when the mark is let go');
  await page.mouse.up();
  for (let i = 0; i < 40 && (await paper()) === wide; i++) await page.waitForTimeout(50);
  assert.ok((await paper()) < wide - 60, 'a wider margin leaves less room for words');
  await shot('document-real-pages');
  await menu('View', 'Ruler');
  await mark('Right margin').waitFor({ state: 'detached' });
  await menu('View', 'Ruler');
  await editor().getByLabel('Zoom', { exact: true }).selectOption('whole');
  await mark('Right margin').waitFor();

  // Hundreds of pages. The time is written down and compared by a person, as machines differ.
  const long = join(home, 'Book.docx');
  make(long, 1200, 9);
  await open(long);
  const time = await editor().evaluate(async (el) => {
    el.querySelectorAll('.para')[600].click();
    await new Promise((done) => setTimeout(done, 1000));
    const times = [];
    for (let i = 0; i < 25; i++) {
      const start = performance.now();
      document.execCommand('insertText', false, 'a');
      await new Promise((done) => requestAnimationFrame(() => setTimeout(done)));
      times.push(performance.now() - start);
    }
    return times.sort((a, b) => a - b)[12];
  });
  const count = (await pageText().textContent()).trim();
  console.log(`     a letter in the middle of ${/\d+$/.exec(count)[0]} pages: ${Math.round(time)} ms`);
}
