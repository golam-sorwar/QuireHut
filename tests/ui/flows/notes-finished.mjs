import assert from 'node:assert/strict';
import { mkdirSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { lineEnd, lineStart } from '../keys.mjs';

const lines = [
  '# Garden plan',
  '',
  'Some __bold__ words, see [the shop](https://a.example/seeds "Seeds") and [[Shopping]].',
  '',
  '* [ ] Order seeds',
  '* plain  ',
  '',
  '|Plant|Count|',
  '|---|--:|',
  '|Beans|12|',
  '',
  '![Outside](https://evil.example/track.png)',
  '',
  '<b onclick="alert(1)">html</b> <img src=x onerror=alert(1)>',
  '',
  'The end',
  '',
];
/** Writing in a note as it is read: every other line keeps its bytes, and nothing written is lost. */
export default async function notesFinished({ page, view, home, answer, shot, crash, remote, errors }) {
  const folder = join(home, 'Notebook');
  mkdirSync(folder);
  // Written by QuireHut before, with the line ends of Windows and signs that QuireHut itself never writes.
  const header = '---\nnote: {"id":"00000000000000000000000000000001","title":"Garden plan","tags":[],"pinned":false,"links":[]}\n---\n';
  const file = join(folder, 'Garden plan.md');
  writeFileSync(file, header + lines.join('\r\n'));
  writeFileSync(join(folder, 'Shopping.md'), '# Shopping\n\n- [ ] milk\n');
  const k = page.keyboard;
  const enter = (name) => view().getByRole('button', { name, exact: true }).filter({ visible: true }).first().press('Enter');
  const field = view().getByRole('textbox', { name: 'Note text' });
  const body = () => readFileSync(file, 'utf8').replace(/^---\r?\n[^]*?\n---\r?\n/, '');
  const until = async (words) => {
    for (let i = 0; i < 80 && !body().includes(words); i++) await page.waitForTimeout(100);
    assert.ok(body().includes(words), words + ' is not in:\n' + body());
  };
  const open = async (name) => {
    await view().getByRole('region', { name: 'Note list' }).getByRole('button', { name, exact: true }).click();
    await page.waitForFunction((t) => [...document.querySelectorAll('[aria-label="Title"]')].some((e) => e.value === t), name);
    await field.waitFor();
  };
  const studio = async () => {
    await k.press('ControlOrMeta+k');
    const box = page.getByRole('combobox', { name: 'Search tools' });
    await box.fill('Notes & Reminders');
    await page.getByRole('option', { selected: true }).filter({ hasText: 'Notes & Reminders' }).waitFor();
    await box.press('Enter');
  };
  await studio();
  await answer(folder);
  await enter('Choose a folder');
  await open('Garden plan');
  // Looks are shown and signs are not. What is not understood stays as it is written, and nothing in a file runs.
  assert.equal(await field.locator('strong').textContent(), 'bold');
  assert.equal(await field.getByRole('heading', { level: 1 }).textContent(), 'Garden plan');
  assert.equal(await field.locator('td').first().textContent(), 'Beans');
  assert.equal(await field.locator('img, script, a, [onclick]').count(), 0);
  assert.ok((await field.textContent()).includes('<b onclick="alert(1)">html</b>'));
  await shot('notes-finished');

  // Every kind of line that is not touched keeps its bytes, whatever is written between them.
  await field.getByText('The end').click();
  await k.press(lineEnd);
  await k.type(' of it.');
  await k.press('Enter');
  await k.type('[] milk');
  await k.press('Enter');
  await k.type('**eggs** and more');
  await until('**eggs** and more');
  assert.equal(body(), [...lines.slice(0, 15), 'The end of it.', '', '- [ ] milk', '- [ ] **eggs** and more', ''].join('\r\n'));
  await field.getByRole('checkbox', { name: 'Order seeds' }).click();
  await until('* [x] Order seeds');
  await field.getByText('12', { exact: true }).click();
  await k.press(lineEnd);
  await k.type('3');
  await k.press('Tab');
  await k.type('Peas');
  await k.press('Tab');
  await k.type('7|8');
  await until('|Beans|123|\r\n| Peas | 7\\|8 |');

  // An input method writes into the page itself. Its word still arrives in the source, once.
  await field.getByText('milk').click();
  await k.press(lineEnd);
  const cdp = await page.context().newCDPSession(page);
  await cdp.send('Input.imeSetComposition', { selectionStart: 1, selectionEnd: 1, text: 'に' });
  await cdp.send('Input.imeSetComposition', { selectionStart: 2, selectionEnd: 2, text: 'にほ' });
  await cdp.send('Input.insertText', { text: '日本' });
  await k.type('!');
  await until('- [ ] milk日本!\r\n');
  assert.equal(await field.getByText('milk日本!').count(), 1);

  // Tools at selected words, a menu behind "/" and notes behind "[[".
  await k.press('Shift+' + lineStart);
  await page.getByRole('group', { name: 'Selected text' }).getByRole('button', { name: 'Selection: Highlight' }).click();
  await until('- [ ] ==milk日本!==');
  await k.press('ArrowRight');
  await k.press('Enter');
  await k.type('see [[sho');
  await page.getByRole('option', { name: 'Shopping' }).waitFor();
  await k.press('Enter');
  await until('see [[Shopping]]');
  await k.press('Enter');
  await k.press('Enter');
  await k.type('/hea');
  await page.getByRole('option', { name: 'Heading 1' }).waitFor();
  await k.press('ArrowDown');
  await k.press('Enter');
  await k.type('Next week');
  await until('## Next week');
  await k.press('ControlOrMeta+a');
  await k.press('Backspace');
  assert.equal((await field.innerText()).trim(), '');
  await k.press('ControlOrMeta+z');
  await until('## Next week');
  assert.ok(body().startsWith(lines.slice(0, 4).join('\r\n')));

  // The source shows the same text, and the choice stays for the next note.
  await enter('View');
  await enter('Show source');
  const source = view().getByLabel('Markdown source', { exact: true });
  assert.ok((await source.inputValue()).includes('__bold__ words'));
  await enter('View');
  await enter('Show source');
  await field.waitFor();

  // Another program changes the file while it is open: neither text replaces the other.
  await view().getByText('Saved', { exact: true }).first().waitFor();
  const other = readFileSync(file, 'utf8') + 'Written elsewhere.\r\n';
  writeFileSync(file, other);
  await field.getByText('Next week').click();
  await k.press(lineEnd);
  await k.type(' or later');
  const both = page.getByRole('button', { name: 'Keep both as two notes' });
  await both.waitFor();
  assert.equal(readFileSync(file, 'utf8'), other);
  assert.ok((await field.textContent()).includes('Next week or later'));
  await both.click();
  await view().getByText('Saved', { exact: true }).first().waitFor();
  assert.equal(readFileSync(file, 'utf8'), other);
  const copy = readdirSync(folder).find((f) => f !== 'Garden plan.md' && f.startsWith('Garden plan'));
  assert.ok(readFileSync(join(folder, copy), 'utf8').includes('## Next week or later'));

  // The application is gone in the middle of a word. What was typed is there again.
  await k.type(', we will see');
  await page.waitForTimeout(150);
  await crash();
  const written = () => readFileSync(join(folder, copy), 'utf8').includes('or later, we will see');
  if (!written()) {
    await page.getByText('Changes that weren’t saved', { exact: true }).waitFor();
    await page.getByRole('button', { name: /^Open .* with its changes$/ }).click();
    await source.waitFor();
    assert.ok((await source.inputValue()).includes('or later, we will see'));
  }
  assert.deepEqual(remote, []);
  assert.deepEqual(errors, []);
}
