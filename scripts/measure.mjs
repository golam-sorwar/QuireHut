#!/usr/bin/env node
// Measures the engine on this computer with generated files and prints a Markdown table.
// Needs release builds: `cargo build --release -p ff-harness -p ff-worker` and Python with Pillow.
import { execFileSync, spawn } from 'node:child_process';
import { openSync, closeSync, writeFileSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync } from 'node:fs';
import { cpus, tmpdir, totalmem } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { blocks, kept, resident } from './growth.mjs';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const home = mkdtempSync(join(tmpdir(), 'ff-measure-'));
const url = 'http://127.0.0.1:4890';
const post = async (path, body) => {
  const r = await fetch(url + path, { method: 'POST', body: JSON.stringify(body) });
  const type = r.headers.get('content-type') ?? '';
  const value = type.includes('json') ? await r.json() : new Uint8Array(await r.arrayBuffer());
  if (!r.ok) throw new Error(JSON.stringify(value));
  return value;
};
const call = (command, args = {}) => post('/call', { do: command, ...args });
const sleep = (ms) => new Promise((ok) => setTimeout(ok, ms));
const pick = async (name) => {
  await post('/shell', [join(home, name)]);
  return (await call('pickFiles'))[0];
};
const rows = [];
const add = (what, value, target) => rows.push(`| ${what} | ${value} | ${target} |`);
const timed = async (f) => {
  const t = performance.now();
  await f();
  return performance.now() - t;
};
const best = async (n, f) => {
  const all = [];
  for (let i = 0; i < n; i++) all.push(await timed(f));
  return all.sort((a, b) => a - b)[Math.floor(n / 2)];
};
const s = (ms) => `${(ms / 1000).toFixed(2)} s`;
const mib = (kib) => `${Math.round(kib / 1024)} MiB`;

/** Memory of the engine and its workers, in KiB. Linux only. */
const linuxFamily = (pid) =>
  readdirSync('/proc')
    .filter((p) => /^\d+$/.test(p))
    .flatMap((p) => {
      try {
        const st = readFileSync(`/proc/${p}/status`, 'utf8');
        const parent = Number(/PPid:\s+(\d+)/.exec(st)[1]);
        return Number(p) === pid || parent === pid ? [Number(/VmRSS:\s+(\d+)/.exec(st)?.[1] ?? 0)] : [];
      } catch {
        return [];
      }
    })
    .reduce((a, b) => a + b, 0);

// macOS reports RSS in KiB. Only count the harness and its direct workers.
const macFamily = (pid) => {
  const list = execFileSync('ps', ['-axo', 'pid=,ppid=,rss='], { encoding: 'utf8' });
  return list
    .trim()
    .split('\n')
    .reduce((total, row) => {
      const [id, parent, rss] = row.trim().split(/\s+/).map(Number);
      return total + (id === pid || parent === pid ? rss : 0);
    }, 0);
};
const family = process.platform === 'darwin' ? macFamily : process.platform === 'linux' ? linuxFamily : null;
const profile = process.env.FF_PROFILE === 'debug' ? 'debug' : 'release';
let server;
// Run separately with --sheets so a long scan does not warm the media benchmarks.
// Every request goes through the actual broker and window worker. No user files.
async function measureSheets() {
  const count = 1_000_000;
  const make = async (n) => {
    const name = 'orders-' + n + '.csv';
    const dest = openSync(join(home, name), 'wx');
    try {
      let block = 'Id,Campus,Status,Quantity,Price,Month,Customer,Group,Method,Description\n';
      for (let i = 0; i < n; i++) {
        block +=
          [
            String(i + 1).padStart(8, '0'),
            i % 2 ? 'Dublin' : 'Cork',
            i & 2 ? 'open' : 'paid',
            (i % 5) + 1,
            '1.25',
            (i % 12) + 1,
            'Customer ' + (i % 81),
            i % 27,
            'Card',
            'Description for a classroom order ' + (i % 61),
          ].join(',') + '\n';
        if (block.length > 262144) {
          writeFileSync(dest, block);
          block = '';
        }
      }
      writeFileSync(dest, block);
    } finally {
      closeSync(dest);
    }
    await post('/shell', [join(home, name)]);
    return (await call('pickFiles', { many: false, kinds: ['file'], any: true }))[0];
  };
  const measure = async (label, task, limit) => {
    let result;
    const duration = await timed(async () => {
      result = await task();
    });
    add(label, Math.round(duration) + ' ms', limit + ' ms');
    return result;
  };
  let file = await make(count);
  const tool = (name, params = {}, saveGrant) =>
    call('runTool', { kind: 'table.' + name, params, handles: [file.handle], saveGrant });
  const first = async () => {
    await tool('preview');
    return tool('window', { preview: true, rows: [1, 2, 3], columns: [1, 2, 3, 4, 5] });
  };
  try {
    const preview = await measure('First CSV rows', first, 300);
    if (preview.data[1].values[0] !== '00000001') throw Error('Missing leading zeros');
    const opened = await measure('Index one million rows', () => tool('open'), 1000);
    if (opened.rows !== count + 1) throw Error('Wrong row count');
    if (family) add('Harness and worker after indexing', mib(family(server.pid)), '600 MiB');
    const query = (q) => tool('view', { query: q });
    const filtered = await measure('Filter one column', () => query({ filters: [{ col: 2, op: 'equals', value: 'Cork' }] }), 100);
    if (filtered.rows !== count / 2 + 1) throw Error('Unexpected filter result');
    await query({});
    const hit = await measure('Find in ten million cells', () => tool('find', { needle: '00999999' }), 300);
    if (hit.count !== 1) throw Error('Unexpected search count');
    await measure('Sort a number', () => query({ sort: [{ col: 4, number: true }] }), 300);
    await query({});
    await measure('Sort text', () => query({ sort: [{ col: 2, number: false }] }), 1000);
    await query({});
    await measure('Find duplicates', () => query({ filters: [{ col: 7, op: 'duplicate', value: '' }] }), 500);
    await query({});
    const config = { rows: 2, columns: 3, values: 4, calc: 'sum', period: 'display' };
    const calculated = { name: 'Amount', expression: '=ROUND(D2*E2, 2)' };
    const totals = await measure('Group by campus and status', () => tool('summary', { config }), 300);
    if (totals.total !== 3000000) throw Error('Unexpected total');
    const amounts = await measure('Calculate and group one million amounts', () => tool('summary', { config, calculated }), 450);
    if (amounts.total !== 3750000) throw Error('Unexpected calculated total');
    if (process.argv.includes('--long')) {
      const excel = join(home, 'amounts.xlsx');
      await post('/shell', [excel]);
      const dest = await call('pickSave', { name: 'amounts.xlsx' });
      await measure('Create and verify a new workbook', () => tool('xlsx', { calculated }, dest.grant), 8000);
      await tool('close');
      await post('/shell', [excel]);
      file = (await call('pickFiles', { many: false, kinds: ['file'], any: true }))[0];
      await measure('First workbook rows', first, 300);
      const full = await measure('Index workbook with one million formulas', () => tool('open'), 3000);
      if (full.rows !== count + 1) throw Error('Missing calculated rows');
      await tool('close');
      file = await make(5 * count);
      const all = await measure('Index five million rows', () => tool('open'), 5000);
      if (all.rows !== 5 * count + 1) throw Error('Wrong long count');
    }
  } finally {
    await tool('close');
  }
}
const sheets = process.argv.includes('--sheets');
try {
  if (!sheets)
    execFileSync(process.platform === 'win32' ? 'python' : 'python3', [
      '-c',
      `
import sys, random
from PIL import Image, ImageFilter
random.seed(4)
d = sys.argv[1]
noise = Image.frombytes("RGB", (1000, 750), random.randbytes(1000 * 750 * 3)).resize((4000, 3000), Image.BICUBIC)
wave = Image.merge("RGB", [Image.linear_gradient("L").resize((4000, 3000)), Image.radial_gradient("L").resize((4000, 3000)), Image.linear_gradient("L").rotate(90).resize((4000, 3000))])
photo = Image.blend(wave, noise.filter(ImageFilter.GaussianBlur(2)), 0.25)
photo.save(d + "/photo.jpg", quality=92)
pages = [photo.resize((1240, 1754)).convert("RGB") for _ in range(100)]
pages[0].save(d + "/long.pdf", save_all=True, append_images=pages[1:], resolution=150)
`,
      home,
    ]);
  mkdirSync(join(home, 'out'));
  server = spawn(join(root, 'target', profile, 'ff-harness'), [join(root, 'apps/desktop/dist'), join(home, 'state'), '4890'], {
    stdio: ['ignore', 'pipe', 'inherit'],
  });
  await new Promise((ok, no) => {
    server.once('error', no);
    server.once('exit', (code) => no(new Error(`The harness exited before listening (${code})`)));
    server.stdout.once('data', ok);
  });

  if (sheets) await measureSheets();
  else await measureMedia();
  console.log(
    `Measured with ${profile} binaries on ${cpus().length} × ${cpus()[0].model.trim()}, ${Math.round(totalmem() / 2 ** 30)} GiB, ${process.platform} ${process.arch}.\n`,
  );
  console.log(`| Measurement | Result | Target |\n| --- | --- | --- |\n${rows.join('\n')}`);
} finally {
  server?.kill();
  rmSync(home, { recursive: true, force: true });
}

async function measureMedia() {
  const run = async (name, steps) => {
    const f = await pick(name);
    const request = { schema: 1, inputs: [{ handle: f.handle, revision: f.revision }], steps };
    const job = await call('start', { request });
    for (;;) {
      const r = await call('snapshot', { job });
      if (['completed', 'failed', 'cancelled'].includes(r.state)) {
        if (r.state !== 'completed') throw new Error(JSON.stringify(r));
        return r;
      }
      await sleep(10);
    }
  };
  let peak = 0;
  const watch = family
    ? setInterval(() => (peak = Math.max(peak, family(server.pid))), process.platform === 'darwin' ? 100 : 25)
    : null;
  watch?.unref();
  const small = [
    { op: 'resize', longest: 1920 },
    { op: 'encode', format: 'jpeg', quality: 85 },
  ];
  add('12 MP JPEG to 1920 px JPEG', s(await best(5, () => run('photo.jpg', small))), 'within 3 s');
  add(
    '12 MP JPEG to at most 200 KB',
    s(
      await best(3, () =>
        run('photo.jpg', [
          { op: 'resize', longest: 1920 },
          { op: 'encode', format: 'jpeg', maxBytes: 200000 },
        ]),
      ),
    ),
    'no target',
  );
  clearInterval(watch);
  if (family && peak) add('Highest sampled RSS during these jobs', mib(peak), 'below 512 MiB');

  const pdf = await pick('long.pdf');
  const first = async () => {
    const o = await call('open', { handle: pdf.handle });
    await call('tile', { session: o.session, page: 0, scale: 1.25, x: 0, y: 0, w: 512, h: 512 });
    return o.session;
  };
  /** The process number of the viewer, or 0. */
  const viewing = () => {
    // Limit argument inspection to children of the disposable test harness.
    const children = execFileSync('ps', ['-axo', 'pid=,ppid='], { encoding: 'utf8' })
      .trim()
      .split('\n')
      .map((line) => line.trim().split(/\s+/))
      .filter(([, ppid]) => Number(ppid) === server.pid);
    if (!children.length) return 0;
    const pids = [server.pid, ...children.map(([pid]) => pid)].join(',');
    const commands = execFileSync('ps', ['-ww', '-p', pids, '-o', 'pid=,args='], { encoding: 'utf8' });
    return Number(commands.split('\n').find((line) => /quirehut-worker\s+view(?:\s|$)/.test(line))?.trim().split(/\s+/)[0] ?? 0);
  };
  const times = [];
  for (let i = 0; i < 5; i++) {
    const begin = performance.now();
    const session = await first();
    times.push(performance.now() - begin);
    await call('close', { session });
  }
  add('First page of a 100-page scan', s(times.sort((a, b) => a - b)[2]), 'within 1.5 s');
  if (family) {
    const settle = async () => {
      await sleep(600);
      return family(server.pid);
    };
    for (let i = 0; i < 5; i++) await call('close', { session: await first() });
    const long = process.argv.includes('--long');
    const cycles = long ? 600 : 30;
    const step = long ? 20 : 10;
    const rss = [await settle()];
    const viewer = long ? viewing() : 0;
    if (long && !viewer) throw Error('Could not observe the viewer process');
    // Only the Mac brings a program that counts the blocks in use of another process.
    const inUse = () => {
      if (!long || process.platform !== 'darwin') return null;
      const options = { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'], maxBuffer: 1 << 28 };
      try {
        return blocks(execFileSync('heap', [String(viewer)], options));
      } catch {
        // A hosted Mac may allow this only to its administrator. Never ask a person for a password.
        return blocks(execFileSync('sudo', ['-n', 'heap', String(viewer)], options));
      }
    };
    const start = inUse();
    for (let i = 1; i <= cycles; i++) {
      await call('close', { session: await first() });
      if (i % step === 0) rss.push(await settle());
    }
    if (rss.some((value) => !Number.isFinite(value) || value <= 0)) throw Error('Missing resident memory sample');
    add(`RSS at baseline and every ${step} open/close cycles through ${cycles}`, rss.map(mib).join(', '), 'no steady growth');
    if (long) {
      if (viewing() !== viewer) throw Error('The viewer was replaced during the measurement');
      const memory = resident(rss, step);
      if (memory.leaks)
        throw Error(`RSS keeps growing by ${Math.round(memory.perCycle)} KiB with every cycle: ${rss.map(mib).join(', ')}`);
      add('RSS growth for each cycle after it settled', `${memory.perCycle.toFixed(1)} KiB`, 'at most 256 KiB');
      if (start !== null) {
        const end = inUse();
        if (kept(start, end, cycles).leaks)
          throw Error(`The viewer kept ${end - start} more memory blocks after ${cycles} cycles`);
        add('Memory blocks the viewer uses, before and after', `${start}, ${end}`, `at most ${cycles / 10} more`);
      }
      const closed = performance.now();
      while (viewing() && performance.now() - closed < 20000) await sleep(500);
      if (viewing()) throw Error('Viewer still holds memory 20 seconds after the last close');
      add('RSS after closing the final document', mib(await settle()), 'viewer stopped');
      await call('close', { session: await first() });
      if (!viewing()) throw Error('The viewer did not restart');
    }
  }

  const f = await pick('photo.jpg');
  const request = {
    schema: 1,
    inputs: [{ handle: f.handle, revision: f.revision }],
    steps: [{ op: 'encode', format: 'avif', quality: 90 }],
  };
  const job = await call('start', { request });
  await sleep(700);
  const stop = await timed(async () => {
    await call('cancel', { job });
    const deadline = performance.now() + 30000;
    for (;;) {
      const { state } = await call('snapshot', { job });
      if (state === 'cancelled') break;
      if (['failed', 'completed'].includes(state) || performance.now() > deadline)
        throw new Error(`Cancellation was not confirmed. Last state was ${state}.`);
      await sleep(5);
    }
  });
  add('Cancelling a running AVIF export', s(stop), 'within 2 s');
}
