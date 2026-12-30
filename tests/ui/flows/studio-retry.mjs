import assert from 'node:assert/strict';
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

/** The source is still editable when the preview fails. Saving must wait for the actual text. */
export default async function ({ studio, page, home, answer, view, told }) {
  const file = join(home, 'Article.md'),
    original = '> ```\n> Sample\n> ```',
    edited = `${original}\n\nঢাকা`;
  writeFileSync(file, original);
  await studio();
  let offline = true;
  await page.route('**/call', (route) => {
    const cmd = route.request().postDataJSON();
    if (offline && cmd.do === 'markdown' && ['look', 'steps'].includes(cmd.ask.wish?.ask))
      return route.fulfill({ status: 400, json: { code: 'io', detail: 'unavailable' } });
    return route.continue();
  });
  await answer(file);
  await Promise.all([told('unavailable'), view().getByRole('button', { name: 'Open…' }).click()]);
  const source = view().getByRole('textbox', { name: 'Markdown source' });
  await Promise.all([told('latest text could not be confirmed'), source.fill(edited)]);
  await Promise.all([told('latest text could not be confirmed'), page.keyboard.press('ControlOrMeta+s')]);
  assert.equal(readFileSync(file, 'utf8'), original);
  assert.equal(await source.inputValue(), edited);
  await view().getByText('Unsaved changes', { exact: true }).waitFor();
  offline = false;
  await Promise.all([told('Saved'), page.keyboard.press('ControlOrMeta+s')]);
  await view().getByRole('document').getByText('ঢাকা').waitFor();
  assert.equal(readFileSync(file, 'utf8'), edited);
}
