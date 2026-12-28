/**
 * Measures Notes & Reminders with 10,000 notes and a note of one megabyte in the real page:
 * `node tests/ui/notes-speed.mjs`. Times end with the next drawn frame. Nothing here passes or fails.
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { cpus } from 'node:os';
import { join } from 'node:path';
import { launch } from './app.mjs';

const count = Number(process.env.FF_NOTES) || 10_000;
const at = (list, q) => [...list].sort((a, b) => a - b)[Math.min(list.length - 1, Math.floor(list.length * q))];
const ms = (n) => `${n.toFixed(n < 10 ? 1 : 0)} ms`;
const said = (list) => `median ${ms(at(list, 0.5))}, p95 ${ms(at(list, 0.95))}, worst ${ms(Math.max(...list))} (${list.length})`;
const part = (i) =>
  `## Part ${i}\n\n${'Plain words with **weight**, *slant*, `code` and [a link](https://a.example/x) fill this line. '.repeat(4)}\n\n- [ ] one of ${i}\n- two\n  - deeper\n\n| Name | Sum |\n| --- | --: |\n| a | ${i} |\n\n`;
let large = '';
for (let i = 0; large.length < 1_000_000; i++) large += part(i);

console.log(`${process.platform}, ${cpus().length} × ${cpus()[0].model}, ${process.env.FF_PROFILE ?? 'debug'} build, ${count} notes`);
const app = await launch({ port: Number(process.env.FF_PORT) || 5990 });
process.on('uncaughtException', async (e) => {
  console.log('stopped:', e.message);
  await app.close();
  process.exit(1);
});
const { page, answer, home } = app;
page.setDefaultTimeout(60_000);
const view = () => page.locator('.host:visible');
const folder = join(home, 'Many');
mkdirSync(folder);
for (let i = 0; i < count; i++)
  writeFileSync(
    join(folder, `Note ${i}.md`),
    `# Note ${i}\n\nThe ${i % 7 ? 'usual' : 'special'} words of number ${i} stand here, with some more after them.\n\n${i % 5 ? 'Nothing to do.' : `- [ ] Task ${i} 2026-12-${String(1 + (i % 28)).padStart(2, '0')}`}\n${'More text to read. '.repeat(i % 40)}\n`,
  );
writeFileSync(join(folder, 'Large.md'), large);
// Files changed in the last two seconds are read again each time, which no notebook of this size is.
await page.waitForTimeout(2500);

/** Runs something in the page and waits until what it leads to has been drawn. */
const timed = async (act, done) => {
  const from = performance.now();
  await act();
  await done();
  await page.evaluate(() => new Promise((ok) => requestAnimationFrame(() => setTimeout(ok))));
  return performance.now() - from;
};
await page.keyboard.press('Control+k');
await page.getByRole('combobox', { name: 'Search tools' }).fill('Notes & Reminders');
await page.waitForTimeout(300);
await page.keyboard.press('Enter');
await answer(folder);
const entry = (name) => view().getByRole('region', { name: 'Note list' }).getByRole('button', { name, exact: true });
const some = () => view().getByRole('region', { name: 'Note list' }).locator('.entry').first().waitFor();
console.log('first reading of the folder:', ms(await timed(() => view().getByRole('button', { name: 'Choose a folder' }).click(), some)));
await page.reload();
await page.getByRole('heading', { level: 1 }).first().waitFor();
await page.keyboard.press('Control+k');
await page.getByRole('combobox', { name: 'Search tools' }).fill('Notes & Reminders');
await page.waitForTimeout(300);
console.log('open the studio:', ms(await timed(() => page.keyboard.press('Enter'), some)));
await page.waitForTimeout(1500);
const search = view().getByRole('searchbox', { name: 'Search notes' });
const found = [];
for (const [words, name] of [
  ['number 8723 stand', 'Note 8723'],
  ['number 42 stand', 'Note 42'],
  ['NUMBER 9001 STAND', 'Note 9001'],
  ['number 777 stand', 'Note 777'],
  ['number 5 stand', 'Note 5'],
])
  found.push(await timed(() => search.fill(words), () => entry(name).waitFor()));
console.log('search in the text:', said(found));
const wide = await timed(() => search.fill('special'), () => view().getByRole('status').filter({ hasText: /^1[ ,.]?429$|^1[ ,.]?429 / }).first().waitFor().catch(() => {}));
console.log('search with many hits:', ms(wide));
const opened = [];
for (const n of [8723, 42, 9001, 777]) {
  await search.fill(`number ${n} stand`);
  await entry(`Note ${n}`).waitFor();
  opened.push(await timed(() => entry(`Note ${n}`).click(), () => page.waitForFunction((t) => [...document.querySelectorAll('[aria-label="Title"]')].some((e) => e.value === t), `Note ${n}`)));
}
console.log('open a note:', said(opened));
await search.fill('');
await some();
const scrolled = await page.evaluate(async () => {
  const list = [...document.querySelectorAll('[aria-label="Notes"].scroll')].find((e) => e.offsetParent),
    took = [];
  for (let i = 0; i < 60; i++) {
    const from = performance.now();
    list.scrollTop += 600;
    await new Promise((ok) => requestAnimationFrame(() => setTimeout(ok)));
    took.push(performance.now() - from);
  }
  return took;
});
console.log('one step of scrolling the list:', said(scrolled));
console.log('open the board:', ms(await timed(() => view().getByRole('button', { name: 'Board', exact: true }).click(), () => view().locator('[data-task]').first().waitFor())));
await page.waitForTimeout(1000);
await view().getByRole('button', { name: 'Notes', exact: true }).click();
await search.fill('Part 900');
await entry('Large').waitFor();
const text = view().getByRole('textbox', { name: /^(Markdown source|Note text)$/ });
console.log('open a note of 1 MB:', ms(await timed(() => entry('Large').click(), () => page.waitForFunction(() => [...document.querySelectorAll('[aria-label="Title"]')].some((e) => e.value === 'Large') && document.querySelector('.regions')?.getAttribute('aria-busy') === 'false'))));
async function type(name) {
  await text.click();
  await page.keyboard.press(name === 'start' ? 'Control+Home' : 'Control+End');
  await page.keyboard.press('End');
  await page.waitForTimeout(800);
  await page.evaluate(() => {
    window.took = [];
    window.each ??= addEventListener(
      'keydown',
      (e) =>
        requestAnimationFrame(() => {
          const c = new MessageChannel();
          c.port1.onmessage = () => window.took.push(performance.now() - e.timeStamp);
          c.port2.postMessage(0);
        }),
      true,
    );
  });
  const letters = 'some more words are written here ';
  for (let i = 0; i < 100; i++) await page.keyboard.type(letters[i % letters.length], { delay: 60 });
  await page.waitForTimeout(2500);
  return said(await page.evaluate(() => window.took));
}
console.log('key to frame at the end of 1 MB:', await type('end'));
console.log('key to frame at the start of 1 MB:', await type('start'));
if (app.errors.length) console.log('errors:', app.errors);
await app.close();
