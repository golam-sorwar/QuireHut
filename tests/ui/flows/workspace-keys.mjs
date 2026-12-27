import { join } from 'node:path';
import print from './spreadsheet-print.mjs';
import search from './document-search.mjs';
import remind from './reminder-restart.mjs';
export default async function workspaceKeys(app) {
  const { page, home } = app;
  await print({ ...app, home: join(home, 'print') });
  await page.evaluate(() => window.dispatchEvent(new Event('afterprint')));
  await page.keyboard.press('ControlOrMeta+w');
  await page.getByRole('region', { name: 'Spreadsheet Studio' }).waitFor({ state: 'hidden' });
  await search({ ...app, home: join(home, 'search') });
  await remind(app);
}
