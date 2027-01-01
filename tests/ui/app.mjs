/** Starts the real application core behind a local page and drives it in Chromium. */
import { mkdtempSync, mkdirSync, rmSync, existsSync, realpathSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { createRequire } from 'node:module';
import { startHarness } from './harness.mjs';
import { prepareFixtures } from './workflows.mjs';
export const root = resolve(import.meta.dirname, '../..');
// NODE_PATH comes first, as in CI. The folder in vendor serves every worktree that links it.
const { chromium } = (() => {
  for (const from of [import.meta.url, join(root, 'vendor/playwright/')])
    try {
      return createRequire(from)('playwright');
    } catch (e) {
      if (e.code !== 'MODULE_NOT_FOUND') throw e;
    }
  throw new Error(
    'The workflows need Playwright, in the version that .github/workflows/ci.yml names: npm install --prefix vendor/playwright playwright@<version>, then node vendor/playwright/node_modules/playwright/cli.js install chromium',
  );
})();

export async function launch({
  port = Number(process.env.FF_PORT) || 4801,
  width = 1280,
  height = 800,
  scale = 1,
  theme = 'light',
  settings = {},
  isolatedCare = false,
  template,
} = {}) {
  // The temporary folder of a Mac is behind a link, and the application keeps the real place of a folder.
  const home = realpathSync(mkdtempSync(join(tmpdir(), 'ff-ui-'))),
    fx = join(home, 'files'),
    out = join(home, 'out');
  mkdirSync(out);
  let server, request, url, browser;
  const start = async () => {
    ({ server, request, url } = await startHarness(
      join(root, 'target', process.env.FF_PROFILE ?? 'debug', 'ff-harness'),
      join(root, 'apps/desktop/dist'),
      join(home, 'state'),
      port,
      isolatedCare ? { env: { ...process.env, HOME: home, USERPROFILE: home, FF_PROGRAMS: '' } } : {},
    ));
  };
  const close = async () => {
    try {
      await browser?.close();
    } finally {
      if (server && server.exitCode === null && server.signalCode === null) {
        const gone = new Promise((ok) => server.once('exit', ok));
        server.kill();
        await gone;
      }
      rmSync(home, { recursive: true, force: true });
    }
  };
  try {
    const supplied = process.env.FF_FIXTURES;
    prepareFixtures(fx, template || (supplied && existsSync(supplied) ? supplied : undefined));
    await start();
    const post = async (p, b) => (await request(p, b)).json();
    const now = await post('/call', { do: 'settings' });
    await post('/call', {
      do: 'setSettings',
      settings: { ...now, theme, ...settings },
    });
    browser = await chromium.launch({ executablePath: process.env.FF_CHROMIUM });
    const ctx = await browser.newContext({
        viewport: { width, height },
        deviceScaleFactor: scale,
      }),
      page = await ctx.newPage(),
      errors = [],
      refused = [],
      remote = [],
      waiting = new Set();
    // To look for a step that relies on the order of answers: each question waits for up to this many milliseconds.
    if (Number(process.env.FF_DELAY) > 0)
      await ctx.route('**/call', async (route) => {
        await new Promise((ok) => setTimeout(ok, Math.random() * Number(process.env.FF_DELAY)));
        await route.continue().catch(() => {});
      });
    page.on('request', (r) => waiting.add(r));
    for (const end of ['requestfinished', 'requestfailed']) page.on(end, (r) => waiting.delete(r));
    page.on('pageerror', (e) => errors.push(String(e)));
    page.on('console', (m) => {
      if (m.type() === 'error' && !/400/.test(m.text())) errors.push(m.text());
    });
    page.on('request', (r) => {
      const target = new URL(r.url());
      if (target.protocol !== 'data:' && target.protocol !== 'blob:' && target.origin !== new URL(url).origin) remote.push(r.url());
    });
    // The page recovers from a stopped worker with a message, which a flow could otherwise pass over.
    page.on('response', async (r) => {
      if (r.status() !== 400) return;
      // Do not print the arguments or error detail: either can contain private data.
      const name = r.url() === url + '/call' ? r.request().postDataJSON()?.do : 'request';
      const error = await r.json().catch(() => null);
      refused.push(`${name} → ${error?.code ?? 'refused'}`);
      if (error?.code === 'workerCrashed' || error?.code === 'internal') errors.push(`${name} failed`);
    });
    // Messages leave by themselves, so they are kept for the report of a failed flow.
    const notices = [],
      began = Date.now();
    // A page binding also injects a script into sandboxed HTML previews.
    page.on('console', (m) => {
      if (m.type() === 'debug' && m.text().startsWith('notice: '))
        notices.push(`${((Date.now() - began) / 1000).toFixed(1)} s ${m.text().slice(8)}`);
    });
    const observeNotices = () => page.evaluate(() =>
      new MutationObserver((all) => {
        for (const m of all) for (const n of m.addedNodes) if (n.classList?.contains('notice')) console.debug('notice: ' + n.textContent);
      }).observe(document, { childList: true, subtree: true }),
    );
    await page.goto(url);
    await observeNotices();
    page.on('domcontentloaded', () => {
      // A force-restart first visits about:blank. Only the app document can produce notices.
      if (page.url() !== 'about:blank') void observeNotices().catch((e) => errors.push(String(e)));
    });
    await page.getByRole('heading', { level: 1 }).waitFor();
    return {
      page,
      errors,
      /** What the engine said no to, in case a flow stops because of it. */
      refused,
      notices,
      remote,
      /** Requests the harness has not answered, to tell a stuck server from a stuck page. */
      waiting: () => [...waiting].map((r) => r.url().replace(url, '')),
      out,
      fx,
      post,
      request: (p, b) => request(p, b),
      home,
      /** Queues the answer to the next native dialog. */
      answer: (...files) =>
        post(
          '/shell',
          files.map((f) => (f.startsWith('/') ? f : join(fx, f))),
        ),
      drop: (...files) =>
        post(
          '/drop',
          files.map((f) => (f.startsWith('/') ? f : join(fx, f))),
        ),
      /** Puts a plain picture on the system's clipboard. */
      clip: (w, h) => post('/clip', [w, h]),
      /** Ends the application the hard way, as a crash would, and starts it again. */
      crash: async () => {
        await page.goto('about:blank');
        const gone = new Promise((ok) => server.once('exit', ok));
        server.kill('SIGKILL');
        await gone;
        await start();
        await page.goto(url);
        await page.getByRole('heading', { level: 1 }).waitFor();
      },
      log: () => post('/log', null),
      close,
    };
  } catch (error) {
    await close();
    throw error;
  }
}
