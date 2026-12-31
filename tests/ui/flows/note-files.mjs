import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdirSync, readdirSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { textEnd } from '../keys.mjs';

/** Word files, tables, a PDF and large pictures dropped into a note, and what can be done with a picture there. */
export default async function noteFiles({ page, view, home, fx, answer, drop, shot }) {
  const folder = join(home, 'Notebook');
  mkdirSync(folder);
  writeFileSync(join(folder, 'Trip.md'), 'What we need\n');
  writeFileSync(join(home, 'Seats.csv'), 'Name,Seat\nAda,4\n"[x](https://a.example)",5\n');
  writeFileSync(join(home, 'First.txt'), '# 1 is no heading here');
  writeFileSync(join(home, 'Second.html'), '<h1>Second</h1><script>alert(1)</script><p>By <b>train</b></p>');
  execFileSync('python3', [
    '-I',
    '-c',
    'import sys\nfrom PIL import Image\nImage.effect_noise((5000, 3000), 90).convert("RGB").save(sys.argv[1])\nImage.new("RGB", (300, 200), "#2f6f8f").save(sys.argv[2])',
    join(home, 'Large.png'),
    join(home, 'Boat.png'),
  ]);
  const large = readFileSync(join(home, 'Large.png'));
  assert.ok(large.length > 8 * 1024 * 1024, 'the picture is too large to be taken as it is');
  const read = (name = 'Trip') => readFileSync(join(folder, name + '.md'), 'utf8');
  const button = (name) => view().getByRole('button', { name, exact: true }).filter({ visible: true }).first();
  const until = async (test, words) => {
    for (let i = 0; i < 150; i++) {
      if (await test()) return;
      await page.waitForTimeout(100);
    }
    assert.fail(words);
  };
  const field = view().getByRole('textbox', { name: 'Note text' });
  const question = page.getByRole('dialog', { name: /^Add / });
  await page.keyboard.press('ControlOrMeta+k');
  await page.getByRole('combobox', { name: 'Search tools' }).fill('Notes & Reminders');
  await page.waitForTimeout(300);
  await page.keyboard.press('Enter');
  await answer(folder);
  await button('Choose a folder').click();
  await field.getByText('What we need').click();
  await page.keyboard.press('End');
  await page.keyboard.press('Enter');
  await page.keyboard.press('Enter');

  // A table comes in as a table, and what looked like a link in a cell is only words.
  await drop(join(home, 'Seats.csv'));
  await question.waitFor();
  await shot('note file question');
  await question.getByRole('button', { name: /^Put the content in the note/ }).click();
  await field.locator('td', { hasText: 'Ada' }).waitFor();
  assert.equal(await field.locator('td .to').count(), 0, 'no link is made from a cell');
  await until(() => /\| Ada \| 4 \|/.test(read()), 'the table is saved');

  // A PDF is a card with its first page. Its text can be put into the note.
  await drop(join(fx, 'survey.pdf'));
  const card = view().getByRole('button', { name: 'survey.pdf' });
  await card.locator('img').waitFor({ timeout: 30000 });
  assert.match(await card.innerText(), /\d+ pages?/);
  await shot('note pdf card');
  await until(() => /"?preview/.test(read()), 'the first page is kept with the note');
  const before = read().length;
  await button('Put the text in the note').click();
  await until(() => read().length > before + 200, 'the text of the PDF is in the note');

  // Pictures: a large one as a smaller copy, and two side by side with a width and a caption.
  await page.keyboard.press(textEnd);
  await drop(join(home, 'Large.png'));
  await view().getByText('Added as a smaller copy: Large.png').waitFor({ timeout: 60000 });
  assert.deepEqual(readFileSync(join(home, 'Large.png')), large, 'the picture itself stays as it was');
  for (const f of readdirSync(join(folder, 'assets'))) assert.ok(statSync(join(folder, 'assets', f)).size <= 8 * 1024 * 1024);
  await page.keyboard.press(textEnd);
  await page.keyboard.press('Enter');
  await page.keyboard.press('Enter');
  await drop(join(home, 'Boat.png'));
  const boat = field.locator('.pic:has(img[alt="Boat"])');
  await boat.waitFor();
  await boat.scrollIntoViewIfNeeded();
  await boat.click();
  const tools = page.getByRole('group', { name: 'Picture', exact: true });
  await tools.getByRole('button', { name: 'Put it beside the picture above' }).click();
  await until(() => /!\[Large\]\([^)]+\)\{width=49%\} !\[Boat\]\([^)]+\)\{width=49%\}/.test(read()), 'they stand side by side');
  const [a, b] = await Promise.all([field.locator('.pic:has(img[alt="Large"])').boundingBox(), boat.boundingBox()]);
  assert.ok(b.x >= a.x + a.width && b.y < a.y + a.height, 'also on the screen');
  await boat.click();
  await tools.getByLabel('Picture width').fill('30');
  await tools.getByRole('button', { name: 'Caption' }).click();
  await tools.getByLabel('Caption', { exact: true }).fill('Our boat');
  await tools.getByRole('button', { name: 'Apply' }).click();
  await until(() => /\(assets\/\w+\.png "Our boat"\)\{width=30%\}/.test(read()), 'the width and the caption are saved');
  await field.locator('.pic', { hasText: 'Our boat' }).click();
  await shot('note picture tools');
  await tools.getByRole('button', { name: 'Show it in full size' }).click();
  await page.getByRole('dialog', { name: 'Our boat' }).getByRole('button', { name: 'Close' }).click();

  // The same tools without the mouse: up to the picture, into its tools, and back to the words.
  await field.focus();
  await page.keyboard.press(textEnd);
  await page.keyboard.press('ArrowLeft');
  await view().getByText(/Press (Shift\+|⇧)F10 for the tools of this picture\./).waitFor();
  await page.keyboard.press('Shift+F10');
  const holds = (what) => until(() => what.evaluate((el) => el === document.activeElement), 'the keyboard is there');
  await holds(tools.getByLabel('Picture width'));
  for (const width of ['35%', '40%']) {
    await page.keyboard.press('ArrowRight');
    await tools.getByText(width).waitFor();
    await holds(tools.getByLabel('Picture width'));
  }
  await until(() => /"Our boat"\)\{width=40%\}/.test(read()), 'the width from the arrow keys is saved');
  await tools.getByRole('button', { name: 'Show it in full size' }).focus();
  await page.keyboard.press('Enter');
  await page.getByRole('dialog', { name: 'Our boat' }).waitFor();
  await page.keyboard.press('Escape');
  await holds(tools.getByRole('button', { name: 'Show it in full size' }));
  await shot('note picture tools from the keyboard');
  await page.keyboard.press('Escape');
  await holds(field);
  await until(async () => !(await tools.count()), 'the tools are gone');
  await page.keyboard.press('Shift+F10');
  await holds(tools.getByLabel('Picture width'));
  await page.keyboard.press('Shift+Tab');
  await holds(field);

  // Several files become a note each.
  const was = read();
  await drop(join(home, 'First.txt'), join(home, 'Second.html'));
  await question.getByRole('button', { name: /^One note for each file/ }).click();
  await until(() => readdirSync(folder).filter((f) => f.endsWith('.md')).length === 3, 'there are two more notes');
  assert.equal(read(), was);
  const all = readdirSync(folder)
    .filter((f) => f.endsWith('.md'))
    .map((f) => readFileSync(join(folder, f), 'utf8'))
    .join('\n');
  assert.ok(all.includes('\\# 1 is no heading here') && all.includes('**train**') && !all.includes('alert('));
}
