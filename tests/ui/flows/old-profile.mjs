import assert from 'node:assert/strict';
import { copyFileSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { checkProfiles } from '../profile-compatibility.mjs';

const hint = 'Data Studio is now Spreadsheet Studio. Your comparisons are under Compare.';
const sort = { op: 'sort', column: 'Amount', descending: false, numeric: true };

function table(sourceName, amounts) {
  const headers = ['ID', 'Amount'];
  return {
    sourceName,
    sourceKind: 'clipboard',
    sheetName: null,
    availableSheets: [],
    delimiter: '\t',
    encoding: 'utf-8',
    dateConvention: 'ymd',
    headers,
    warnings: [],
    columns: headers.map((name, index) => ({
      index,
      name,
      inferred: index ? 'number' : 'text',
      emptyCount: 0,
      hasLeadingZeros: !index,
      hasLongDigits: false,
    })),
    rows: amounts.map((amount, index) => ({ sourceRow: index + 2, cells: ['00' + (index + 1), amount] })),
  };
}

// Files use the 1.0.1 on-disk shapes, including recovery parts for pasted rows.
// Do not construct them through the current app's save commands.
function profile(home, theme) {
  const config = join(home, 'state', 'config');
  const draft = join(home, 'state', 'cache', 'unsaved', 'earlier');
  const recipes = join(config, 'recipes');
  const source = join(home, 'incoming');
  const target = join(home, 'results');
  for (const path of [draft, recipes, source, target]) mkdirSync(path, { recursive: true });
  const save = (path, value) => {
    writeFileSync(path, JSON.stringify(value));
    return path;
  };
  const settings = {
    theme,
    homeSet: 'fresh',
    pins: ['data-studio'],
    favourites: ['data-studio', 'merge'],
    shortcuts: { find: 'Mod+Shift+F' },
  };
  const preferences = save(join(config, 'settings.json'), settings);
  const files = [90, 180].map((degrees) =>
    save(join(recipes, 'Turn ' + degrees + '.json'), {
      version: 1,
      input: 'image',
      steps: [{ op: 'rotate', degrees }],
      output: { name: '{stem}-turned.{ext}', conflict: 'number' },
    }),
  );
  files.push(
    save(join(config, 'folders.json'), [
      { id: 'photos', name: 'New photos', recipe: 'Turn 90', enabled: false, recursive: true, source, target },
    ]),
  );
  const steps = save(join(home, 'steps.json'), { version: 1, steps: [{ ...sort, descending: true }] });
  const options = {
    version: 1,
    mappings: [],
    trim: false,
    ignoreCase: false,
    normalizePhone: false,
    defaultCountryCode: null,
    dateWindowDays: null,
    amountTolerance: null,
    defaultCurrency: null,
    requireMatchingCurrency: false,
  };
  const mapping = save(join(home, 'mapping.json'), {
    version: 1,
    name: 'Receipts',
    options: {
      ...options,
      trim: true,
      mappings: ['ID', 'Amount'].map((name) => ({
        left: name,
        right: name,
        isKey: name === 'ID',
        isAmount: name === 'Amount',
        isDate: false,
        isCurrency: false,
        isPhone: false,
      })),
    },
  });
  save(join(draft, 'pair-1'), table('Ledger', ['34', '20']));
  save(join(draft, 'pair-2'), table('Receipts', ['35', '20']));
  save(join(draft, 'pair.review'), {
    name: 'Ledger and Receipts',
    left: { Table: 'pair-1' },
    right: { Table: 'pair-2' },
    options,
    decisions: [],
    check: '',
    when: 1740000000,
    transforms: { left: { steps: [sort], applied: [], saved: false }, right: { steps: [], applied: [], saved: true } },
  });
  const originals = [...files, steps, mapping].map((path) => [path, readFileSync(path)]);
  return { settings, preferences, steps, mapping, source, target, originals };
}

export default async function oldProfile({ page, view, home, fx, post, tool, press, answer, crash, openBatch, shot }) {
  await page.setViewportSize({ width: 1024, height: 640 });
  await tool('Data Studio', 'Spreadsheet Studio');
  const message = page.getByText(hint, { exact: true });
  assert.equal(await message.count(), 0, 'no rename hint on a new install');
  const { settings, preferences, steps, mapping, source, target, originals } = profile(
    home,
    (await post('/call', { do: 'settings' })).theme,
  );
  const started = [];
  page.on('request', (request) => {
    if (!request.url().endsWith('/call')) return;
    const call = request.postDataJSON();
    if (['start', 'saveWatch', 'runTool', 'startTransfer', 'recover'].includes(call.do)) started.push(call.kind ?? call.do);
  });
  await crash();
  const pin = page.getByRole('list', { name: 'Pinned' }).getByRole('button', { name: 'Spreadsheet Studio', exact: true });
  const recover = page.getByRole('button', { name: 'Open Ledger and Receipts with its changes' });
  await recover.waitFor();
  await Promise.all([
    page.waitForResponse(
      (response) => response.url().endsWith('/call') && response.request().postDataJSON().do === 'setSettings' && response.ok(),
    ),
    pin.click(),
  ]);
  const studio = view().getByRole('heading', { name: 'Spreadsheet Studio', exact: true });
  await studio.waitFor();
  await message.waitFor();
  await page.waitForFunction(() => getComputedStyle(document.querySelector('.notice')).opacity === '1');
  await shot('old-profile');
  assert.equal(await message.count(), 1);
  assert.deepEqual(started, []);
  await crash();
  await pin.click();
  await studio.waitFor();
  assert.equal(await message.count(), 0, 'the hint is shown once, even across restarts');
  const after = JSON.parse(readFileSync(preferences, 'utf8'));
  for (const [key, value] of Object.entries(settings)) assert.deepEqual(after[key], value);
  assert.equal(after.spreadsheetNameSeen, true);

  await openBatch();
  await view().locator('summary').filter({ hasText: 'Recipes' }).click();
  for (const degrees of [90, 180]) {
    await view()
      .getByText('Turn ' + degrees, { exact: true })
      .click();
    assert.equal(await view().getByLabel('What to do').inputValue(), 'preset');
    assert.match(await view().locator('ol.steps').innerText(), new RegExp(String(degrees)));
  }
  await view().locator('summary').filter({ hasText: 'Folder rules' }).click();
  const rule = view().getByRole('switch', { name: 'New photos' });
  assert.equal(await rule.getAttribute('aria-checked'), 'false');
  copyFileSync(join(fx, 'hills.jpg'), join(source, 'photo.jpg'));
  assert.deepEqual(started, [], 'no work starts when opening an old profile or choosing a recipe');

  await page.getByRole('button', { name: 'Home', exact: true }).click();
  await recover.click();
  await view().getByRole('tab', { name: 'Transform (1)', selected: true }).waitFor();
  await view().getByLabel('Queued transform steps').waitFor();
  const match = view().getByRole('button', { name: 'Match columns', exact: true });
  assert.equal(await match.isDisabled(), true);
  assert.deepEqual(started, ['recover'], 'do not apply queued steps during recovery');
  await press('Apply preview');
  await view().getByLabel('Applied transform steps').waitFor();
  await view().getByRole('tab', { name: 'Pasted cells (2)', exact: true }).click();
  await view().getByRole('tab', { name: 'Transform (0)' }).click();
  await answer(steps);
  await press('Load steps');
  await view()
    .getByText(/Steps loaded/)
    .waitFor();
  assert.equal(await match.isDisabled(), true);
  await press('Apply preview');
  await match.click();
  await view().getByText('Advanced matching rules').click();
  await answer(mapping);
  await press('Load profile');
  await view().getByRole('button', { name: 'Load profile', disabled: false, exact: true }).waitFor();
  assert.equal(await view().getByLabel('Profile name').inputValue(), 'Receipts');
  assert.equal(await view().getByLabel('Trim outer spaces').isChecked(), true);
  assert.equal(await view().getByLabel('Identifies a row, mapping 1', { exact: true }).isChecked(), true);
  await press('Compare tables');
  await view().getByText('2/2 · 2/2', { exact: true }).waitFor();
  await view().getByRole('button', { name: 'Changed (1)', exact: true }).waitFor();
  const review = view().getByRole('tabpanel', { name: 'Review differences' });
  assert.deepEqual(
    await review
      .getByRole('strong')
      .filter({ hasText: /^00[12]$/ })
      .allTextContents(),
    ['002', '001'],
  );
  await shot('old-profile-review');
  assert.deepEqual(readdirSync(target), []);
  for (const [file, before] of originals) assert.deepEqual(readFileSync(file), before);

  await checkProfiles({ page, view, home, post, crash });
}
