import assert from 'node:assert/strict';
import { mkdirSync, readFileSync, readdirSync, renameSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

export default async function linkedTable({page, home, post, answer, shot, view}) {
  const folder=join(home,'Notes'), file=join(home,'Orders.csv');
  mkdirSync(folder);
  writeFileSync(file,'Order,Value\n000127,42\n000128,52\n');
  await post('/open',[file]);
  const grid=view().getByRole('grid');
  await grid.press('ControlOrMeta+Home');
  await page.keyboard.press('ArrowDown');
  await page.keyboard.press('Shift+ArrowRight');
  const button=(name,where=view())=>where.getByRole('button',{name,exact:true}).filter({visible:true}).first();
  await button('Show all tools').click();
  await button('Add to note').click();
  await answer(folder);
  const dialog=page.getByRole('dialog',{name:'Add to note'});
  await button('Choose a folder',dialog).click();
  await dialog.getByLabel('Include a table I can refresh').check();
  await button('Add link',dialog).click();
  const linked=view().getByRole('region',{name:'Linked places'});
  await linked.getByRole('cell',{name:'000127'}).waitFor();
  await linked.getByRole('cell',{name:'42'}).waitFor();
  const path=join(folder,readdirSync(folder).find(n=>n.endsWith('.md')));
  const before=readFileSync(path,'utf8');
  writeFileSync(file,'Order,Value\n000127,43\n000128,52\n');
  const preview=async()=>{
    await button('Refresh',linked).click();
    await answer(file);
    await button('Choose updated file',linked).click();
    const modal=page.getByRole('dialog',{name:'Review table changes'});
    await modal.getByText('B2',{exact:true}).waitFor();
    await modal.getByText('43',{exact:true}).waitFor();
    return modal;
  };
  await button('Cancel',await preview()).click();
  assert.equal(readFileSync(path,'utf8'),before);
  const modal=await preview();
  await shot('table-refresh');
  await button('Update table',modal).click();
  await linked.getByRole('cell',{name:'43'}).waitFor();
  let saved = false;
  for (let i = 0; i < 150; i++) {
    if (readFileSync(path, 'utf8').includes('\\"43\\"')) {
      saved = true;
      break;
    }
    await page.waitForTimeout(100);
  }
  assert.ok(saved, 'linked note did not save the refreshed table value');
  const after=readFileSync(path,'utf8');
  assert.match(after,/000127/);
  assert.notEqual(after,before);
  renameSync(file,join(home,'Later.csv'));
  await button('Refresh',linked).click();
  await linked.getByText(/file is missing/).waitFor();
  assert.equal(readFileSync(path,'utf8'),after);
  await linked.getByRole('cell',{name:'43'}).waitFor();
}
