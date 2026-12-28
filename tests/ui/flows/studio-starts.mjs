import assert from 'node:assert/strict';

/** The file window offers what the studio can open, and nothing else. */
const offers = {
  sheet: ['Open spreadsheet', (only) => assert.deepEqual([...only].sort(), ['csv', 'ods', 'tsv', 'xlsm', 'xlsx'])],
  document: ['Open document', (only) => assert.ok(only.includes('docx') && !only.some((e) => ['pdf', 'md', 'png', 'json', 'csv', 'xlsx', 'ods'].includes(e)))],
};

export default async function studioStarts({ page, tool, view, shot, answer }) {
  for (const [name, title, kind] of [
    ['Spreadsheet Studio', "See what's in your sheet", 'sheet'],
    ['Document Studio', 'Read or write anything', 'document'],
    ['Notes & Reminders', "What's on your mind?", 'notes'],
    ['API Studio', "Test it before it's built", 'api'],
  ]) {
    if (kind === 'api') {
      await tool('Developer Tools');
      const tab = view().getByRole('tab', { name: /API Studio/ });
      await tab.focus();
      await page.keyboard.press('Enter');
    } else await tool(name);
    const scene = view().locator('.scene.' + kind);
    await scene.getByRole('heading', { name: title, exact: true }).waitFor();
    for (const [width, height] of [
      [900, 600],
      [1024, 640],
      [1920, 1080],
      [1440, 900],
    ]) {
      await page.setViewportSize({ width, height });
      await page.evaluate(() => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))));
      assert.ok(
        await scene.evaluate((el) => el.clientWidth > 0 && el.scrollWidth <= el.clientWidth + 1),
        name + ' fits ' + width,
      );
    }
    await page.evaluate(() => document.fonts.ready);
    await shot('start-' + kind);
    if (offers[kind]) {
      const [label, check] = offers[kind];
      await answer();
      const asked = page.waitForRequest((r) => r.url().endsWith('/call') && r.postDataJSON().do === 'pickFiles');
      await scene.getByRole('button', { name: label, exact: true }).click();
      const request = (await asked).postDataJSON();
      check(request.only);
      assert.ok(!request.any, label + ' offers every kind of file');
    }
  }
}
