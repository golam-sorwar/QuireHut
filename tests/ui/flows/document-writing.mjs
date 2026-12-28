import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { join } from 'node:path';
import { lineEnd } from '../keys.mjs';

/** Writing by hand: a ready start, undo in steps, "/" and a selection made with the mouse. */
export default async function documentWriting({ page, home, out, post, answer, view, shot, tool }) {
  const button = (name, where = view()) => where.getByRole('button', { name, exact: true });
  const editor = view().getByRole('region', { name: 'Word copy' });
  const line = (n) => editor.locator(`[data-at="${n - 1}"]`);
  const words = async (n) => line(n).evaluate((el) => el.value ?? el.textContent);
  const keys = page.keyboard;

  await tool('Document Studio');
  await view().locator('.starts .start').first().waitFor();
  await shot('document-start');
  await button(/^Letter/).click();
  await editor.getByText('[Your name]', { exact: true }).first().waitFor();
  assert.equal(await words(11), 'Dear [name],');
  await shot('document-letter');

  const source = join(home, 'Visit.docx'),
    copy = join(out, 'Visit.docx');
  execFileSync('python3', [
    '-I',
    '-c',
    `import sys
from docx import Document
d = Document()
for t in ['The garden opens in spring', 'Bring good shoes and water', 'We leave at nine']: d.add_paragraph(t)
d.save(sys.argv[1])`,
    source,
  ]);
  await post('/open', [source]);
  await editor.getByText('We leave at nine').waitFor();

  // Two words typed in one go are taken back word by word, not letter by letter and not all at once.
  await line(3).click();
  await line(3).press(lineEnd);
  await keys.type(' sharp today');
  assert.equal(await words(3), 'We leave at nine sharp today');
  await keys.press('ControlOrMeta+z');
  const once = await words(3);
  assert.ok(once.startsWith('We leave at nine sharp') && !once.includes('t'.concat('oday')), once);
  await keys.press('ControlOrMeta+z');
  await keys.press('ControlOrMeta+z');
  assert.equal(await words(3), 'We leave at nine');

  // From inside the first paragraph into the second.
  const spot = (n, at) =>
    line(n).evaluate((el, at) => {
      const box = el.getBoundingClientRect();
      const probe = document.createElement('span');
      const look = getComputedStyle(el);
      probe.style.cssText = `position:fixed;visibility:hidden;white-space:pre;font:${look.font}`;
      probe.textContent = (el.value ?? el.textContent).slice(0, at);
      el.parentElement.append(probe);
      const left = box.left + parseFloat(look.borderLeftWidth) + parseFloat(look.paddingLeft) + probe.getBoundingClientRect().width;
      probe.remove();
      return { x: left, y: box.top + Math.min(box.height / 2, 14) };
    }, at);
  await line(1).click();
  const from = await spot(1, 4),
    to = await spot(2, 10);
  await page.mouse.move(from.x, from.y);
  await page.mouse.down();
  await page.mouse.move((from.x + to.x) / 2, (from.y + to.y) / 2, { steps: 4 });
  await page.mouse.move(to.x, to.y, { steps: 4 });
  await page.mouse.up();
  const bar = page.getByRole('group', { name: 'Selected text' });
  await bar.waitFor();
  await shot('document-selection');
  await button('Selection: Bold', bar).click();
  await shot('document-selection-bold');
  await keys.press('Escape');

  // "/" at the end of a paragraph.
  await line(3).click();
  await line(3).press(lineEnd);
  await keys.press('Enter');
  await keys.type('Tasks');
  await keys.type(' /');
  const list = page.getByRole('listbox', { name: 'Insert' });
  await list.waitFor();
  await shot('document-slash');
  await keys.type('head');
  assert.equal(await list.getByRole('option').count(), 3);
  await keys.press('ArrowDown');
  await keys.press('Enter');
  await list.waitFor({ state: 'hidden' });
  assert.equal((await words(4)).trim(), 'Tasks');
  await line(4).press(lineEnd);
  await keys.press('Enter');
  await keys.type('Either/or stays as it is');
  assert.equal(await list.count(), 0);

  await answer(copy);
  await keys.press('ControlOrMeta+s');
  await editor.getByText(/Word copy saved/).waitFor({ timeout: 30000 });
  const read = JSON.parse(
    execFileSync('python3', [
      '-I',
      '-c',
      `import sys, json
from docx import Document
d = Document(sys.argv[1])
print(json.dumps([[p.text, p.style.name, ''.join(r.text for r in p.runs if r.bold)] for p in d.paragraphs]))`,
      copy,
    ]).toString(),
  );
  assert.deepEqual(read.map((p) => p[0].trim()), [
    'The garden opens in spring',
    'Bring good shoes and water',
    'We leave at nine',
    'Tasks',
    'Either/or stays as it is',
  ]);
  assert.equal(read[0][2], 'garden opens in spring');
  assert.ok('Bring good shoes'.startsWith(read[1][2]) && read[1][2].length >= 8, read[1][2]);
  assert.match(read[3][1], /Heading 2/);
}
