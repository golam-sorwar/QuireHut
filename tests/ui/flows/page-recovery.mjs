import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { appendFileSync, copyFileSync, existsSync, readFileSync, readdirSync, rmSync, statSync } from 'node:fs';
import { join } from 'node:path';

/** Edits of pictures and the fields of a new form are in no file yet, and still come back after the program was killed. */
export default async function pageRecovery({
  page,
  view,
  answer,
  fx,
  home,
  out,
  tool,
  press,
  saveAs,
  choose,
  told,
  crash,
  shot,
}) {
  const file = (name) => join(home, name);
  for (const name of ['hills.jpg', 'portrait.jpg', 'form.pdf']) copyFileSync(join(fx, name), file(name));
  const originals = ['hills.jpg', 'portrait.jpg', 'form.pdf'].map((n) => readFileSync(file(n)));
  const root = join(home, 'state', 'cache', 'unsaved');
  const drafts = () =>
    existsSync(root)
      ? readdirSync(root, { recursive: true, withFileTypes: true })
          .filter((f) => f.isFile())
          .map((f) => join(f.parentPath, f.name))
      : [];
  // A draft is written under another name first. When that is gone before it is read, the folder is looked at again.
  const kept = () => {
    for (;;)
      try {
        return drafts().map((f) => ({ text: readFileSync(f, 'utf8'), mode: statSync(f).mode & 0o777 }));
      } catch (e) {
        if (e.code !== 'ENOENT') throw e;
      }
  };
  const holds = (text) => kept().some((draft) => draft.text.includes(text));
  const until = async (test, what) => {
    for (const end = Date.now() + 20000; Date.now() < end; await page.waitForTimeout(100)) if (await test()) return;
    assert.fail(`never happened: ${what}`);
  };
  const tab = (name) => view().getByRole('tab', { name, exact: true }).click();
  const open = async (name) => {
    await answer(file(name));
    await page.keyboard.press('ControlOrMeta+o');
    await view()
      .getByRole('heading', { name: `Image studio · ${name}` })
      .waitFor();
  };
  const size = async (side, value) => {
    // The unit is part of the name of the field.
    const field = view().getByRole('textbox', { name: new RegExp(`^${side}`) });
    await field.fill(value);
    await field.press('Enter');
  };
  const saveCopy = async (name) => {
    const button = view().getByRole('button', { name: 'Save a copy', exact: true });
    await until(() => button.isEnabled(), 'the result is ready');
    await answer(join(out, name));
    await button.click();
    await until(() => existsSync(join(out, name)), `${name} is saved`);
    return readFileSync(join(out, name));
  };
  const back = page.getByRole('heading', { name: 'Changes that weren’t saved' });
  const entry = (name) => page.getByRole('button', { name: `Open ${name} with its changes` });

  // A picture is cropped, gets words and another size. Its copy shows what has to come back.
  await open('hills.jpg');
  await tab('Crop');
  await size('Width', '800');
  await size('Height', '500');
  await tab('Annotate');
  await view().getByRole('radio', { name: 'Text', exact: true }).click();
  await press('Add text');
  await view().getByRole('textbox', { name: 'Text', exact: true }).fill('North meadow');
  await tab('Resize');
  await size('Width', '400');
  await until(() => holds('North meadow'), 'the edits are kept');
  for (const { mode } of kept()) if (process.platform !== 'win32') assert.equal(mode, 0o600);
  const wanted = await saveCopy('before.jpg');
  await until(() => !drafts().length, 'a saved picture leaves nothing behind');
  await tab('Export');
  const quality = view().getByRole('slider', { name: 'Quality' });
  await quality.press('ArrowLeft');
  const lower = await quality.inputValue();
  await until(() => holds('North meadow'), 'a change after saving is kept');

  // A second picture keeps its own edits.
  await open('portrait.jpg');
  await tab('Rotate');
  await press('Right');
  await until(() => drafts().length === 2, 'both pictures are kept');

  // Ten new fields, and a field of the document with another name.
  await tool('Create form fields');
  await choose(file('form.pdf'));
  const names = () => view().locator('.order .name').allInnerTexts();
  await view().getByRole('button', { name: /^news/ }).waitFor();
  for (const kind of ['text', 'multiline', 'date', 'checkbox', 'radio', 'dropdown', 'list', 'signature', 'text', 'text']) {
    await view().getByLabel('Kind of field').selectOption(kind);
    await press('Add field');
  }
  await view().getByRole('textbox', { name: 'Name', exact: true }).fill('total');
  await view().getByLabel('Help text').fill('All of it');
  await view().getByRole('switch', { name: 'Numbers only' }).click();
  await view().getByRole('button', { name: /^news/ }).click();
  await view().getByRole('textbox', { name: 'Name', exact: true }).fill('newsletter');
  await press('Remove name');
  await press('Move total up');
  const layout = await names();
  assert.equal(layout.length, 11);
  await until(() => holds('All of it') && holds('newsletter'), 'the fields are kept');

  await crash();
  await back.waitFor();
  for (const name of ['hills.jpg', 'portrait.jpg', 'form.pdf']) await entry(name).waitFor();
  assert.equal(await page.getByText(/Picture edits/).count(), 2);
  assert.equal(await page.getByText(/Form fields/).count(), 1);
  assert.ok(!(await page.content()).includes(home), 'the page never sees a folder');
  await page.setViewportSize({ width: 1024, height: 640 });
  await back.scrollIntoViewIfNeeded();
  await shot('page-recovery-home');
  await page.setViewportSize({ width: 1280, height: 800 });
  assert.equal(await page.evaluate(() => document.documentElement.scrollWidth > innerWidth), false);

  // The same picture, down to its bytes once the last change is taken back.
  await entry('hills.jpg').click();
  await view().getByRole('heading', { name: 'Image studio · hills.jpg' }).waitFor();
  await view().getByText('Unsaved changes', { exact: true }).waitFor();
  await tab('Export');
  assert.equal(await quality.inputValue(), lower);
  await until(() => view().getByRole('button', { name: 'Save a copy', exact: true }).isEnabled(), 'the picture is shown');
  await shot('page-recovery-picture');
  await quality.press('ArrowRight');
  assert.deepEqual(await saveCopy('after.jpg'), wanted);
  await until(() => !holds('North meadow'), 'the saved picture is no longer kept');

  // The form is laid out again and can be made.
  await page.getByRole('button', { name: 'Home', exact: true }).click();
  await entry('form.pdf').click();
  await view()
    .getByRole('button', { name: /^newsletter/ })
    .waitFor();
  assert.deepEqual(await names(), layout);
  await shot('page-recovery-form');
  await press('Make the form');
  const made = await saveAs('form-made.pdf');
  const read = JSON.parse(execFileSync('qpdf', ['--json', '--json-key=acroform', made]).toString());
  const fields = read.acroform.fields.map((f) => f.fullname);
  for (const name of [
    'newsletter',
    'total',
    'text',
    'text-2',
    'multiline',
    'date',
    'checkbox',
    'radio',
    'dropdown',
    'list',
    'signature',
  ])
    assert.ok(fields.includes(name), `${name} in ${fields}`);
  assert.ok(!fields.includes('name') && !fields.includes('news'), String(fields));
  await until(() => !holds('newsletter'), 'the saved form is no longer kept');

  // Undoing everything leaves nothing to come back, also for an entry that was opened again.
  await page.getByRole('button', { name: 'Home', exact: true }).click();
  await entry('portrait.jpg').click();
  await view().getByText('Unsaved changes', { exact: true }).waitFor();
  await view().getByRole('button', { name: 'Undo', exact: true }).click();
  await view().getByText('No changes', { exact: true }).waitFor();
  await until(() => !drafts().length, 'nothing is kept once everything is undone');
  await crash();
  await page.waitForTimeout(500);
  assert.equal(await back.count(), 0);

  // Another version of the picture never takes the edits, and neither does a missing one.
  const turn = async () => {
    await open('portrait.jpg');
    await tab('Rotate');
    await press('Right');
    await until(() => drafts().length === 1, 'the picture is kept');
  };
  await turn();
  await crash();
  appendFileSync(file('portrait.jpg'), 'x');
  await Promise.all([told('portrait.jpg has changed since'), entry('portrait.jpg').click()]);
  assert.equal(await page.getByRole('heading', { name: /Image studio/ }).count(), 0);
  rmSync(file('portrait.jpg'));
  await Promise.all([told('portrait.jpg isn’t where it was'), entry('portrait.jpg').click()]);
  await page.getByRole('button', { name: 'Discard unsaved work in portrait.jpg' }).click();
  await page.getByRole('dialog').getByRole('button', { name: 'Discard', exact: true }).click();
  await back.waitFor({ state: 'detached' });
  assert.deepEqual(drafts(), []);

  // Edits that would not come back are not passed over in silence.
  copyFileSync(join(fx, 'portrait.jpg'), file('portrait.jpg'));
  await open('portrait.jpg');
  appendFileSync(file('portrait.jpg'), 'x');
  await tab('Rotate');
  await press('Right');
  const lost = view().getByText(/^The file changed on disk, so these changes/);
  await lost.waitFor();
  await page.setViewportSize({ width: 1024, height: 640 });
  await page.waitForTimeout(1500);
  await shot('page-recovery-refused');
  await page.setViewportSize({ width: 1280, height: 800 });
  await view().getByRole('button', { name: 'Undo', exact: true }).click();
  await lost.waitFor({ state: 'detached' });
  assert.deepEqual(drafts(), []);
  await page.getByRole('button', { name: 'Close portrait.jpg', exact: true }).click();

  // Nothing of a protected document is kept, and the page says so.
  execFileSync('qpdf', ['--encrypt', '', 'owner', '256', '--', file('form.pdf'), file('locked.pdf')]);
  await tool('Create form fields');
  await choose(file('locked.pdf'));
  await view().getByRole('button', { name: /^news/ }).waitFor();
  await press('Add field');
  const locked = view().getByText('Changes to a protected file can’t come back after a crash.', { exact: false });
  await locked.waitFor();
  assert.deepEqual(drafts(), []);
  await page.setViewportSize({ width: 1024, height: 640 });
  const at = await locked.boundingBox();
  assert.ok(at.y > 0 && at.y + at.height < 640, 'the note is seen without scrolling');
  await shot('page-recovery-protected');
  await page.setViewportSize({ width: 1280, height: 800 });

  // Turning the setting off takes away what is kept, and nothing is written again.
  copyFileSync(join(fx, 'portrait.jpg'), file('portrait.jpg'));
  await turn();
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  const setting = page.getByRole('switch', { name: 'Keep unfinished work if the app closes' });
  await page.getByRole('tab', { name: 'Privacy' }).click();
  await setting.click();
  await until(() => !drafts().length, 'turning it off removes what is kept');
  await page.getByRole('button', { name: /^Switch to portrait\.jpg/ }).click();
  await press('Right');
  await page.waitForTimeout(1500);
  assert.deepEqual(drafts(), []);
  await crash();
  await page.waitForTimeout(500);
  assert.equal(await back.count(), 0);
  assert.deepEqual(
    ['hills.jpg', 'portrait.jpg', 'form.pdf'].map((n) => readFileSync(file(n))),
    originals,
    'the originals stay as they were',
  );
}
