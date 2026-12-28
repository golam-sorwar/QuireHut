import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { execFileSync } from 'node:child_process';
import { join } from 'node:path';
import { root } from '../app.mjs';

/** The four studios share one frame: the same places and heights, and no tool that is cut off or lost. */
export default async function studioDesign({ page, tool, view, post, home, answer, shot }) {
  execFileSync('python3', ['-I', join(root, 'tests/fixtures/features/make.py'), home]);
  const notebook = join(home, 'Design notebook');
  mkdirSync(notebook);
  writeFileSync(join(notebook, 'Plan.md'), '# Plan\n\n- [ ] Order seeds\n');
  const press = (name) => view().getByRole('button', { name, exact: true }).first().click();
  const open = {
    sheet: async () => {
      await post('/open', [join(home, 'orders.xlsx')]);
      await view().getByRole('grid', { name: 'Orders' }).waitFor({ timeout: 30000 });
    },
    document: async () => {
      await tool('Document Studio');
      await press('New document');
      await view().locator('.paper-sheet .block').first().waitFor();
    },
    notes: async () => {
      await tool('Notes & Reminders');
      await answer(notebook);
      await press('Choose a folder');
      await view().locator('.inbox .entry').first().click();
      await view().getByRole('button', { name: 'Bold', exact: true }).waitFor();
    },
    api: async () => {
      await tool('Developer Tools');
      await view().getByRole('tab', { name: /API Studio/ }).click();
      await press('New project');
      await view().getByLabel('Address', { exact: true }).waitFor();
    },
  };
  const chosen = async (menu, name) => {
    await page.getByRole('group', { name: menu, exact: true }).getByRole('button', { name, exact: true }).click();
    await page.locator('.context-menu').waitFor({ state: 'detached' });
  };
  const rightClick = {
    notes: async () => {
      const row = view().locator('.inbox .entry').first();
      await row.click({ button: 'right' });
      await chosen('Note', 'Pin');
      await view().getByRole('button', { name: 'Unpin note', exact: true }).waitFor();
      // The menu key opens the same menu, and Escape gives the focus back to the note. The element is held, because
      // a changed note can take another place in the list.
      const held = await row.elementHandle();
      await held.focus();
      await page.keyboard.press('Shift+F10');
      await page.locator('.context-menu').waitFor();
      await page.keyboard.press('Escape');
      assert.ok(await held.evaluate((el) => el === document.activeElement), 'The focus returns to the note');
    },
    api: async () => {
      const rows = view().locator('[data-request]');
      await rows.first().click({ button: 'right' });
      await chosen('Request', 'Duplicate');
      assert.equal(await rows.count(), 2);
      await rows.last().click({ button: 'right' });
      await chosen('Request', 'Remove');
      assert.equal(await rows.count(), 1);
    },
  };
  // A tool of each rank, so that hiding and showing is seen for all of them.
  const ranked = { sheet: 'Clean', document: 'Insert table', notes: 'Insert table' };
  for (const [kind, start] of Object.entries(open)) {
    await start();
    const studio = view().locator(`[data-studio="${kind}"]`).last();
    for (const [width, height] of [
      [1440, 900],
      [1024, 640],
      [1440, 900],
    ]) {
      await page.setViewportSize({ width, height });
      await page.waitForTimeout(200);
      const at = `${kind} at ${width}`;
      const row = await view()
        .locator('.studio-head .commands')
        .evaluate((el) => ({ room: el.clientWidth, used: el.scrollWidth, high: el.offsetHeight }));
      assert.ok(row.used <= row.room + 1, `Tools fit: ${at} (${row.used} in ${row.room})`);
      assert.ok(row.high >= 40 && row.high <= 48, `One row of tools: ${at} is ${row.high} high`);
      const bar = await view().locator('.status-bar').evaluate((el) => ({ high: el.offsetHeight, wide: el.scrollWidth - el.clientWidth }));
      assert.ok(bar.high >= 32 && bar.high <= 34, `Slim last line: ${at} is ${bar.high} high`);
      assert.ok(bar.wide <= 1, `Nothing leaves the last line: ${at}`);
      assert.ok((await studio.evaluate((el) => getComputedStyle(el).getPropertyValue('--accent'))).trim(), at);
      if (ranked[kind]) {
        const last = view().locator('.studio-head').getByRole('button', { name: ranked[kind], exact: true });
        const more = view().getByRole('button', { name: 'Show all tools', exact: true });
        if (width === 1440) assert.ok(await last.isVisible(), `${ranked[kind]} is in the row: ${at}`);
        else if (!(await last.isVisible())) {
          await more.click();
          await last.waitFor();
          await view().getByRole('button', { name: 'Show fewer tools', exact: true }).click();
          await last.waitFor({ state: 'hidden' });
        }
      }
    }
    // The sizes of a window whose text is twice as large. What folds must still have its button in sight.
    for (const [width, height] of [
      [720, 450],
      [512, 320],
    ]) {
      await page.setViewportSize({ width, height });
      await page.waitForTimeout(200);
      const more = view().getByRole('button', { name: 'Show all tools', exact: true });
      if (await more.count()) {
        const box = await more.boundingBox();
        assert.ok(box.x + box.width <= width, `Show all tools is in sight: ${kind} at ${width}`);
      }
      const bar = await view().locator('.status-bar').evaluate((el) => {
        const last = el.querySelector('[aria-label="Zoom in"]')?.getBoundingClientRect().right ?? 0;
        return { wide: el.scrollWidth - el.clientWidth, last };
      });
      assert.ok(bar.wide <= 1 && bar.last <= width, `The last line fits: ${kind} at ${width}`);
    }
    await page.setViewportSize({ width: 1440, height: 900 });
    await shot('design-' + kind);
    if (rightClick[kind]) await rightClick[kind]();
  }
}
