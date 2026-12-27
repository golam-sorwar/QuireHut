import assert from 'node:assert/strict';

export default async function studioStarts({ page, tool, view, shot }) {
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
  }
}
