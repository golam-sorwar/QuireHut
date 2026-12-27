import assert from 'node:assert/strict';
import {writeFileSync,readFileSync} from 'node:fs';
import {join} from 'node:path';

export default async function sheetWindow({page,home,out,post,answer,shot,view,menu}) {
 const file=join(home,'register.csv');
 const rows=1000000;
 const chunk=Array.from({length:10000},(_,i)=>[String(i+1).padStart(6,'0'),i%2?'Dublin':'Cork',i%30,'Quirehut',i%3?'paid':'open'].join(',')).join('\n')+'\n';
 writeFileSync(file,'Order,Campus,Units,Name,Status\n'+chunk.repeat(rows/10000));
 const commands=[],sizes=[];
 page.on('request',req=>{
  if(req.url().endsWith('/call') && req.postDataJSON().do==='runTool')commands.push(req.postDataJSON().kind)
 });
 page.on('response',r=>{
  if(r.url().endsWith('/call')&&r.request().postDataJSON().kind?.startsWith('table.')){
    const n=r.headers()['content-length'];
    if(n)sizes.push(Number(n));
  }
 });
 await page.setViewportSize({width:1440,height:900});
 const start=Date.now();
 await post('/open',[file]);
 const grid=view().getByRole('grid');
 await grid.getByText('000001',{exact:true}).first().waitFor({timeout:30000});
 const first=Date.now()-start;
 await view().getByText('1,000,000 rows',{exact:true}).waitFor({timeout:60000});
 console.log('Million-row app open in ms',first,Date.now()-start);
 await grid.press('ControlOrMeta+End');
 await grid.getByText('010000',{exact:true}).first().waitFor();
 await shot('sheet-end');
 await grid.press('ControlOrMeta+Home');
 await grid.press('ArrowRight');
 const enter=async (name)=>view().getByRole('button',{name,exact:true}).first().press('Enter');
 await enter('Filter');
 await view().getByLabel('Value',{exact:true}).pressSequentially('Cork');
 await enter('Apply filter');
 await view().getByText('500,000 of 1,000,000 rows',{exact:true}).waitFor({timeout:30000});
 await view().getByText('Column B',{exact:true}).waitFor();
 await shot('sheet-filter');
 await enter('Close Filter');
 await enter('Find');
 await view().getByLabel('Find in sheet').pressSequentially('000127');
 await enter('Find next');
 await view().getByText('100 matches',{exact:true}).waitFor({timeout:60000});
 await view().getByText('A128',{exact:true}).waitFor();
 await shot('sheet-found');
 await enter('Close Find');
 const copy=join(out,'cork.csv');
 await answer(copy);
 await menu('File','Save visible rows as CSV');
 await view().getByText('Saved a CSV copy of the visible rows.',{exact:true}).waitFor({timeout:60000});
 const saved=readFileSync(copy,'utf8');
 assert.equal(saved.trim().split('\n').length,500001);
 assert.ok(saved.includes('000127,Cork'));
 assert.ok(!saved.includes('Dublin'));
 await enter('Original order');
 await view().getByText('1,000,000 rows',{exact:true}).waitFor();
 assert.ok(commands.includes('table.window'));
 assert.ok(!commands.some(n=>n==='sheet.content'||n==='data.import'));
 assert.ok(sizes.length&&sizes.every(n=>n<=1000000));
}
