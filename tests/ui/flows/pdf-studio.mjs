import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

/** Split and search must hand over the same edited session, even before a copy has been saved. */
export default async function pdfStudio({page, fx, view, drop, menu, saveAs}) {
  const source = join(fx, 'survey.pdf');
  const before = readFileSync(source);
  const toolbar = view().getByRole('toolbar', { name: 'PDF tools' });
  const button = (where, name) => where.getByRole('button', {name, exact:true});
  await drop('survey.pdf');
  await view().locator('.pages canvas').first().waitFor();
  await button(toolbar, 'Edit').click();
  await view().getByRole('radio', {name: 'Lines'}).click();
  const jump = view().getByRole('textbox',{name:'Go to page'});
  await jump.fill('2');
  await jump.press('Enter');
  await view().getByRole('button', {name:/Edit text: Site measurements/}).click();
  await page.keyboard.type('Site visits');
  await page.keyboard.press('Enter');
  await view().getByRole('button', {name:/Edit text: Site visits/}).waitFor();
  await menu('Pages', 'Organise pages');
  await button(view().locator('.grid'), 'Page 2').click();
  const task = view().locator('.pdf-task');
  for (const route of ['toolbar', 'search']) {
    if (route === 'toolbar') {
      await button(toolbar, 'Split').click();
      await button(task, 'One PDF').click();
      assert.equal(await view().locator('.grid').isVisible(), false, 'only the Split panel can select pages during a task');
      await view().locator('.pages canvas').first().waitFor();
    } else {
      await button(view(), 'Find a tool').click();
      const query = view().getByLabel('Tool name', {exact:true});
      await query.fill('save just page 2');
      await query.press('Enter');
    }
    await button(task, 'Select page 2').and(page.locator('[aria-pressed=true]')).waitFor();
    await button(task, 'Extract').click();
    const copy = await saveAs(route+'.pdf');
    assert.equal(execFileSync('qpdf',['--show-npages',copy]).toString().trim(),'1');
    const words = execFileSync('pdftotext',[copy,'-']).toString();
    assert.match(words,/Site visits/);
    assert.doesNotMatch(words,/Site measurements|Appendix 1/);
    assert.deepEqual(readFileSync(source),before);
    await button(task,'Close panel').click();
    await task.waitFor({state:'detached'});
    await button(view().locator('.grid'), 'Page 2').and(page.locator('[aria-pressed=true]')).waitFor();
  }
  await menu('Scan & read', 'Read and search');
  await jump.fill('5');
  await jump.press('Enter');
  await view().locator('.pages [data-page="4"] canvas').first().waitFor();
  await button(view(), 'Find a tool').click();
  const search = view().getByLabel('Tool name', {exact:true});
  await search.fill('Save selected pages as PDF');
  await search.press('Enter');
  await button(task, 'Next thumbnails').click();
  await button(task, 'Select page 5').and(page.locator('[aria-pressed=true]')).waitFor();
  await button(task,'Close panel').click();
  await task.waitFor({state:'detached'});
  await menu('Pages', 'Organise pages');
  await button(toolbar, 'Split').click();
  await button(view(),'Save draft copy').waitFor();
  await task.getByLabel('Ranges',{exact:true}).fill('1-3; 5-6');
  await task.getByText('pages 1-3').waitFor();
  assert.ok(await button(task,'Select page 2').isDisabled(), 'grouped ranges cannot be flattened by a thumbnail');
  await button(task, 'One PDF').click();
  await button(task, 'Separate files').click();
  assert.equal(await task.getByLabel('Ranges',{exact:true}).inputValue(),'1-3; 5-6');
  await button(toolbar,'Merge').click();
  await button(page,'Keep working').click();
  assert.equal(await task.getByLabel('Ranges',{exact:true}).inputValue(),'1-3; 5-6');
  assert.deepEqual(readFileSync(source),before);

}
