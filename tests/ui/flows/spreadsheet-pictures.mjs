import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

const python = (code, ...args) => execFileSync('python3', ['-I', '-c', code, ...args], { encoding: 'utf8' });
const digest = (file) => createHash('sha256').update(readFileSync(file)).digest('hex');

/** A price list with pictures of another program gets a photo in a cell. The saved copy has every picture in its place. */
export default async function spreadsheetPictures({ page, home, out, post, view, answer, shot, crash }) {
  const source = join(home, 'Prices.xlsx'),
    photo = join(home, 'Harbour.jpg'),
    plain = join(home, 'Mark.png'),
    dest = join(out, 'Prices.xlsx');
  python(
    String.raw`
import sys,openpyxl
from PIL import Image,ImageDraw
from openpyxl.drawing.image import Image as Shown
from openpyxl.drawing.spreadsheet_drawing import TwoCellAnchor,AnchorMarker
source,photo,plain=sys.argv[1:4]
def draw(name,size,colour,**more):
    im=Image.new('RGB',size,colour); d=ImageDraw.Draw(im)
    w,h=size
    d.ellipse((w*.1,h*.1,w*.5,h*.9),fill='#ffffff'); d.rectangle((w*.6,h*.3,w*.9,h*.7),fill='#203040')
    im.save(name,**more)
draw(source+'.logo.png',(240,80),'#0a7d5a'); draw(source+'.chair.png',(160,160),'#c2410c')
draw(plain,(200,100),'#6a4ce2')
exif=Image.Exif(); exif[0x010F]='SecretCam'; exif.get_ifd(0x8825).update({1:'N',2:(53.0,20.0,30.0),3:'W',4:(6.0,15.0,0.0)})
draw(photo,(640,360),'#257de0',exif=exif,quality=90)
b=openpyxl.Workbook(); s=b.active; s.title='Prices'
s.append(['Our shop',None,None,None]); s.append(['Item','Price','Photo','Note'])
for i in range(3,31): s.append(['Item %d'%i,i*1.5,None,'In stock'])
s.row_dimensions[1].height=48; s.row_dimensions[5].height=75; s.column_dimensions['C'].width=22; s.column_dimensions['A'].width=24
s.freeze_panes='A3'
logo=Shown(source+'.logo.png'); logo.width,logo.height=180,60; s.add_image(logo,'A1')
chair=Shown(source+'.chair.png'); chair.anchor=TwoCellAnchor('twoCell',AnchorMarker(2,95250,6,0),AnchorMarker(3,0,10,0)); s.add_image(chair)
b.save(source)`,
    source,
    photo,
    plain,
  );
  const before = digest(source);
  await page.setViewportSize({ width: 1024, height: 640 });
  await post('/open', [source]);
  const pane = view().getByRole('region', { name: 'Spreadsheet Studio' });
  const grid = pane.getByRole('grid');
  const pictures = grid.locator('.picture[tabindex]');
  /** The logo, the chair, the photo and the mark, by their numbers in the file. */
  const own = (at) => grid.locator(`.picture[tabindex][data-picture="${at + 1}"]`);
  const ready = () => pane.locator('[role=grid]:not([inert])').waitFor();
  const until = async (count) => {
    for (let i = 0; i < 200 && (await pictures.locator('img').count()) !== count; i++) await page.waitForTimeout(50);
    assert.equal(await pictures.locator('img').count(), count);
    await ready();
  };
  const menu = async (name, item) => {
    await pane
      .getByRole('group', { name: /menus$/ })
      .getByRole('button', { name, exact: true })
      .click();
    await page.getByRole('button', { name: item, exact: true }).last().click();
  };
  const tidy = (b) => ({ x: Math.round(b.x), y: Math.round(b.y), width: Math.round(b.width), height: Math.round(b.height) });
  /** From the corner of the grid, which moves when a message comes or goes. */
  const placeOf = async (at) => {
    const [box, all] = [await own(at).boundingBox(), await grid.boundingBox()];
    return tidy({ ...box, x: box.x - all.x, y: box.y - all.y });
  };
  /** Waits until the picture is somewhere else than before and stays there. */
  const moved = async (at, old) => {
    let last = '',
      still = 0;
    for (let i = 0; i < 200; i++) {
      await page.waitForTimeout(100);
      await ready();
      const now = JSON.stringify(await placeOf(at));
      still = now !== JSON.stringify(old) && now === last ? still + 1 : 0;
      if (still > 6) return JSON.parse(now);
      last = now;
    }
    assert.fail(`the picture did not move from ${JSON.stringify(old)}`);
  };
  await until(2);
  await pane.getByRole('button', { name: 'Save a copy', exact: true, disabled: false }).waitFor();
  // The pixels are really drawn, and nothing is stretched.
  for (const [at, ratio] of [
    [0, 3],
    [1, 1],
  ]) {
    const [natural, box] = await own(at).evaluate((el) => {
      const img = el.querySelector('img');
      return [img.naturalWidth / img.naturalHeight, el.clientWidth / el.clientHeight];
    });
    assert.ok(Math.abs(natural - ratio) < 0.02, `${at} ${natural}`);
    assert.ok(at === 1 || Math.abs(box - ratio) < 0.15, `${at} ${box}`);
  }
  await shot('spreadsheet-pictures-opened');
  // The logo lies on frozen rows and stays when the list is scrolled.
  const logo = await placeOf(0);
  await grid.evaluate((el) => (el.scrollTop = 200));
  await page.waitForTimeout(200);
  assert.deepEqual(await placeOf(0), logo);
  await shot('spreadsheet-pictures-scrolled');
  await grid.evaluate((el) => (el.scrollTop = 0));

  await grid.press('ControlOrMeta+Home');
  for (const key of ['ArrowDown', 'ArrowDown', 'ArrowDown', 'ArrowDown', 'ArrowRight', 'ArrowRight']) await grid.press(key);
  await answer(photo);
  await menu('Insert', 'Picture in this cell…');
  await until(3);
  await pane.getByText(/Details such as the place and the camera were left out/).waitFor();
  await shot('spreadsheet-pictures-new');
  assert.equal(await own(2).evaluate((el) => el === document.activeElement), true);
  await page.keyboard.press('Enter');
  const dialog = page.getByRole('dialog', { name: 'Describe the picture' });
  await dialog.getByLabel('What the picture shows').fill('The harbour in the evening');
  await shot('spreadsheet-pictures-words');
  await dialog.getByRole('button', { name: 'Save description' }).click();
  await grid.getByRole('group', { name: 'The harbour in the evening' }).waitFor();

  // A second one is made larger and moved with the keyboard, and with the mouse.
  await ready();
  await grid.focus();
  await grid.press('ControlOrMeta+Home');
  for (let i = 0; i < 11; i++) await grid.press('ArrowDown');
  await answer(plain);
  await menu('Insert', 'Picture in this cell…');
  await until(4);
  const small = await placeOf(3);
  for (let i = 0; i < 8; i++) await page.keyboard.press('Alt+ArrowRight');
  const large = await moved(3, small);
  assert.ok(large.width > small.width * 1.3, JSON.stringify([small, large]));
  await page.keyboard.press('ArrowRight');
  const beside = await moved(3, large);
  assert.ok(Math.abs(beside.x - large.x - 10) < 4, JSON.stringify([large, beside]));
  const corner = await grid.boundingBox();
  const at = (x, y) => [corner.x + beside.x + x, corner.y + beside.y + y];
  await page.mouse.move(...at(10, 10));
  await page.mouse.down();
  await page.mouse.move(...at(60, 40), { steps: 5 });
  await page.mouse.move(...at(110, 66), { steps: 5 });
  await page.mouse.up();
  const dragged = await moved(3, beside);
  assert.ok(
    Math.abs(dragged.x - beside.x - 100) < 6 && Math.abs(dragged.y - beside.y - 56) < 20,
    JSON.stringify([beside, dragged]),
  );
  await shot('spreadsheet-pictures-moved');
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.waitForTimeout(300);
  await shot('spreadsheet-pictures-wide');
  // Back to where it was, and there again.
  await grid.press('ControlOrMeta+z');
  await moved(3, dragged);
  await grid.press('ControlOrMeta+y');
  await moved(3, beside);
  await own(3).focus();
  await page.keyboard.press('Delete');
  await until(3);
  await grid.press('ControlOrMeta+z');
  await until(4);
  // A new row above takes the photo along.
  await grid.press('ControlOrMeta+Home');
  await grid.press('ArrowDown');
  await grid.press('ArrowDown');
  await page.waitForTimeout(300);
  const photoAt = await placeOf(2);
  await menu('Insert', 'Insert row above');
  const lower = await moved(2, photoAt);
  assert.ok(Math.abs(lower.y - photoAt.y - 28) <= 1, JSON.stringify([photoAt, lower]));
  // The application ends without saving. The recovery copy has the new pictures too.
  await grid.press('ControlOrMeta+Home');
  const unsaved = [await placeOf(1), await placeOf(2), await placeOf(3)];
  await page.waitForTimeout(3000);
  await crash();
  await post('/open', [source]);
  await page.getByRole('button', { name: 'Restore edits', exact: true }).click();
  await until(4);
  assert.deepEqual([await placeOf(1), await placeOf(2), await placeOf(3)], unsaved);
  await answer(dest);
  await pane.getByRole('button', { name: 'Save a copy', exact: true }).click();
  await pane.getByText('Saved', { exact: true }).waitFor();
  const found = JSON.parse(
    python(
      String.raw`
import sys,json,zipfile,hashlib,io,openpyxl
from PIL import Image
old,new,photo,plain=sys.argv[1:5]
def media(name):
    z=zipfile.ZipFile(name); return {n:z.read(n) for n in z.namelist() if n.startswith('xl/media/')}
a,b=media(old),media(new)
s=openpyxl.load_workbook(new).active
def of(i):
    f=i.anchor._from; t=getattr(i.anchor,'to',None); p=i.anchor.pic
    return [type(i.anchor).__name__,f.row,f.col,t and t.row,t and t.col,p.nvPicPr.cNvPr.descr]
def pixels(data): return hashlib.sha256(Image.open(io.BytesIO(data)).convert('RGB').tobytes()).hexdigest()
jpeg=[d for n,d in b.items() if n.endswith('.jpeg')]
raw=open(photo,'rb').read()
print(json.dumps({
 'pictures':[of(i) for i in s._images],
 'kept':all(b.get(n)==d for n,d in a.items()),
 'plain':open(plain,'rb').read() in b.values(),
 'photo':len(jpeg)==1 and pixels(jpeg[0])==pixels(raw),
 'clean':b'SecretCam' in raw and not any(b'SecretCam' in d or b'Exif' in d for d in jpeg),
 'cells':[s['A3'].value,s['A4'].value,s.row_dimensions[6].height],
}))`,
      source,
      dest,
      photo,
      plain,
    ),
  );
  const [first, chair, harbour, mark] = found.pictures;
  assert.deepEqual(first.slice(0, 3), ['OneCellAnchor', 0, 0]);
  assert.deepEqual(chair.slice(0, 5), ['TwoCellAnchor', 7, 2, 11, 3]);
  assert.deepEqual(harbour, ['TwoCellAnchor', 5, 2, 5, 2, 'The harbour in the evening']);
  assert.equal(mark[0], 'TwoCellAnchor');
  delete found.pictures;
  assert.deepEqual(found, { kept: true, plain: true, photo: true, clean: true, cells: [null, 'Item 3', 75] });
  assert.equal(digest(source), before);
  // The saved copy looks the same.
  const here = [await placeOf(1), await placeOf(2), await placeOf(3)];
  await post('/open', [dest]);
  for (let i = 0; i < 100 && (await view().count()) !== 1; i++) await page.waitForTimeout(50);
  await page.waitForTimeout(500);
  await until(4);
  const there = [await placeOf(1), await placeOf(2), await placeOf(3)];
  for (const [i, box] of here.entries())
    for (const key of ['width', 'height'])
      assert.ok(Math.abs(box[key] - there[i][key]) <= 2, `${i} ${key} ${JSON.stringify([here, there])}`);
  await shot('spreadsheet-pictures-again');
}
