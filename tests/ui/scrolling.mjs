/** Sample actual reader canvases during a sustained scroll and a reversal. */
import assert from 'node:assert/strict';
import { launch } from './app.mjs';

for (const scale of [1, 2]) {
  const app = await launch({ scale, isolatedCare: true });
  const { page } = app;
  try {
    for (const file of ['reader-text.pdf', 'reader-scan.pdf']) {
      await app.answer(file);
      await page.keyboard.press('Control+o');
      await page.locator('.pages .surface > .layer canvas').first().waitFor();
      const result = await page.locator('.pages').evaluate(async (root, scan) => {
        const stride = root.querySelector('[data-page]').getBoundingClientRect().height + 18;
        const rect = root.getBoundingClientRect(),
          x = rect.left + rect.width / 2 + 21,
          y = rect.top + rect.height / 2;
        const at = (selector, px = x) =>
          [...root.querySelectorAll(selector)].find((node) => {
            const b = node.getBoundingClientRect();
            return b.top <= y && y < b.bottom && b.left <= px && px < b.right;
          });
        const frame = () => new Promise(requestAnimationFrame);
        const detail = '.surface > .layer canvas';
        async function settle(index) {
          const start = performance.now();
          const onPage = '[data-page="' + index + '"] ';
          while (!at(onPage + detail)) {
            if (performance.now() - start > 10000) throw Error('Missing detail on page ' + index);
            await frame();
          }
          if (scan) {
            // The left margin alternates between red and black on successive pages.
            const sheet = at(onPage + '.surface').getBoundingClientRect();
            const px = sheet.left + (20 / 595) * sheet.width;
            let canvas;
            while (!(canvas = at(onPage + detail, px))) {
              if (performance.now() - start > 10000) throw Error('Missing page marker');
              await frame();
            }
            const b = canvas.getBoundingClientRect();
            const [red, green] = canvas
              .getContext('2d')
              .getImageData(((px - b.left) * canvas.width) / b.width, ((y - b.top) * canvas.height) / b.height, 1, 1).data;
            if (green > 20 || Math.abs(red - (index % 2) * 255) > 20) throw Error('Stale page marker on page ' + index);
          }
          return Math.round(performance.now() - start);
        }
        await settle(0);
        const intervals = [];
        let samples = 0,
          missing = 0,
          preview = 0,
          gap = 0,
          longest = 0,
          previous = await frame();
        for (let i = 1; i <= 312; i++) {
          root.scrollTop = ((i <= 240 ? i : 480 - i) * stride) / 24;
          const now = await frame();
          intervals.push(now - previous);
          previous = now;
          if (!at('.surface')) {
            gap = 0;
            continue;
          }
          samples++;
          if (at(detail)) gap = 0;
          else if (at('.surface > .preview canvas')) {
            preview++;
            gap = 0;
          } else {
            missing++;
            longest = Math.max(longest, ++gap);
          }
        }
        const settleMs = await settle(7);
        intervals.sort((a, b) => a - b);
        return {
          samples,
          missing,
          preview,
          longest,
          settleMs,
          p95FrameMs: Math.round(intervals[Math.floor(intervals.length * 0.95)]),
          errors: root.querySelectorAll('.failed').length,
        };
      }, file === 'reader-scan.pdf');
      console.log(JSON.stringify({ scale, file, ...result }));
      assert.ok(result.samples > 260, 'Reader must keep mounting visible pages');
      assert.ok(result.missing < result.samples / 2, 'Missing content for most of the scroll');
      assert.equal(result.errors, 0);
      await page.keyboard.press('Control+w');
      await page.locator('.pages').waitFor({ state: 'detached' });
    }
    assert.deepEqual(app.remote, []);
    assert.deepEqual(app.errors, []);
    assert.deepEqual(app.refused, []);
  } finally {
    await app.close();
  }
}
