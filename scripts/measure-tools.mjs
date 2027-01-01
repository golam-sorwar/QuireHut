#!/usr/bin/env node
// Measures editing tools on this computer with generated files and prints a Markdown table.
// Needs release builds: `cargo build --release -p ff-harness -p ff-worker`, Python with Pillow,
// ffmpeg and pdftotext.
import { execFileSync } from 'node:child_process';
import { existsSync, mkdtempSync, rmSync, statSync } from 'node:fs';
import { cpus, tmpdir, totalmem } from 'node:os';
import { delimiter, dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { startHarness } from '../tests/ui/harness.mjs';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const home = mkdtempSync(join(tmpdir(), 'ff-measure-tools-'));
const post = async (path, body) => {
  const r = await request(path, body);
  if (!r.ok) throw new Error(`${path} failed (${r.status}): ${(await r.text()).slice(0, 300)}`);
  const type = r.headers.get('content-type') ?? '';
  return type.includes('json') ? r.json() : new Uint8Array(await r.arrayBuffer());
};
const call = (command, args = {}) => post('/call', { do: command, ...args });
const sleep = (ms) => new Promise((ok) => setTimeout(ok, ms));
const pick = async (name) => {
  await post('/shell', [join(home, name)]);
  return (await call('pickFiles'))[0];
};
const rows = [];
const add = (what, value) => rows.push(`| ${what} | ${value} |`);
const timed = async (f) => {
  const t = performance.now();
  await f();
  return performance.now() - t;
};
const median = (all) => {
  const sorted = [...all].sort((a, b) => a - b);
  return sorted[Math.floor(sorted.length / 2)];
};
const best = async (n, f) => {
  const all = [];
  for (let i = 0; i < n; i++) all.push(await timed(f));
  return median(all);
};
const s = (ms) => `${(ms / 1000).toFixed(2)} s`;

const findProgram = (name) => {
  const exts = process.platform === 'win32' ? ['.exe', '.cmd', ''] : [''];
  const dirs = [
    '/usr/bin',
    '/opt/homebrew/bin',
    '/usr/local/bin',
    'C:\\Program Files\\FFmpeg\\bin',
    ...(process.env.PATH ?? '').split(delimiter),
  ];
  for (const dir of dirs.filter(Boolean)) {
    for (const ext of exts) {
      const path = join(dir, name + ext);
      if (existsSync(path)) return path;
    }
  }
  throw new Error(`Install ${name} to make and check the measured files.`);
};
const pythonWithPillow = () => {
  const names = process.platform === 'win32' ? ['python', 'python3'] : ['python3', 'python3.14', 'python'];
  for (const name of names) {
    try {
      execFileSync(name, ['-c', 'import PIL'], { stdio: 'ignore' });
      return name;
    } catch {
      // Try the next interpreter.
    }
  }
  throw new Error('Python with Pillow is needed to make the measured photo.');
};

const fixtures = String.raw`
import sys, random
from PIL import Image, ImageFilter
random.seed(4)
d = sys.argv[1]
noise = Image.frombytes("RGB", (1000, 750), random.randbytes(1000 * 750 * 3)).resize((4000, 3000), Image.BICUBIC)
wave = Image.merge("RGB", [Image.linear_gradient("L").resize((4000, 3000)), Image.radial_gradient("L").resize((4000, 3000)), Image.linear_gradient("L").rotate(90).resize((4000, 3000))])
photo = Image.blend(wave, noise.filter(ImageFilter.GaussianBlur(2)), 0.25)
photo.save(d + "/photo.jpg", quality=92)

filler = ["survey", "report", "page", "line", "field", "value", "sample", "record", "north", "south", "river", "hill", "plant", "water", "table", "note"]
pages = []
for page in range(6):
    lines = []
    for row in range(8):
        words = [filler[(page * 8 + row + col * 3) % len(filler)] for col in range(8)]
        if page == 0 and row == 1:
            words[0] = "SECRET"
        lines.append(" ".join(words))
    pages.append(lines)

objects = []
def add(data):
    if isinstance(data, str):
        data = data.encode("latin-1")
    objects.append(data)
    return len(objects)

font = add("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>")
streams = []
for lines in pages:
    parts = []
    for i, line in enumerate(lines):
        parts.append("BT /F1 12 Tf 50 %d Td (%s) Tj ET" % (750 - i * 28, line))
    content = "\n".join(parts).encode("latin-1")
    streams.append(add(("<< /Length %d >>stream\n" % len(content)).encode("latin-1") + content + b"\nendstream"))
pages_id = len(objects) + len(pages) + 1
kids = []
for sid in streams:
    kids.append(add("<< /Type /Page /Parent %d 0 R /MediaBox [0 0 595 842] /Contents %d 0 R /Resources << /Font << /F1 %d 0 R >> >> >>" % (pages_id, sid, font)))
add("<< /Type /Pages /Count %d /Kids [%s] >>" % (len(kids), " ".join("%d 0 R" % k for k in kids)))
catalog = add("<< /Type /Catalog /Pages %d 0 R >>" % pages_id)

out = bytearray(b"%PDF-1.7\n")
offsets = []
for i, obj in enumerate(objects, 1):
    offsets.append(len(out))
    out += ("%d 0 obj\n" % i).encode("latin-1") + obj + b"\nendobj\n"
xref = len(out)
out += ("xref\n0 %d\n0000000000 65535 f \n" % (len(objects) + 1)).encode("latin-1")
for offset in offsets:
    out += ("%010d 00000 n \n" % offset).encode("latin-1")
out += ("trailer\n<< /Size %d /Root %d 0 R >>\nstartxref\n%d\n%%%%EOF\n" % (len(objects) + 1, catalog, xref)).encode("latin-1")
open(d + "/six-pages.pdf", "wb").write(out)
`;

const profile = process.env.FF_PROFILE === 'debug' ? 'debug' : 'release';
let server, request;
try {
  const python = pythonWithPillow();
  execFileSync(python, ['-c', fixtures, home]);
  const ffmpeg = findProgram('ffmpeg');
  execFileSync(
    ffmpeg,
    [
      '-v',
      'error',
      '-y',
      '-f',
      'lavfi',
      '-i',
      'testsrc2=s=1920x1080:r=25:d=20',
      '-c:v',
      'libx264',
      '-preset',
      'veryfast',
      '-crf',
      '23',
      '-pix_fmt',
      'yuv420p',
      join(home, 'clip.mp4'),
    ],
    { stdio: ['ignore', 'ignore', 'inherit'] },
  );
  for (let i = 0; i < 5; i++) {
    execFileSync(
      ffmpeg,
      [
        '-v',
        'error',
        '-y',
        '-f',
        'lavfi',
        '-i',
        `testsrc2=s=1280x720:r=25:d=2:start=${i * 50}`,
        '-c:v',
        'libx264',
        '-preset',
        'veryfast',
        '-crf',
        '23',
        '-pix_fmt',
        'yuv420p',
        join(home, `clip-${i}.mp4`),
      ],
      { stdio: ['ignore', 'ignore', 'inherit'] },
    );
  }
  const pdftotext = findProgram('pdftotext');
  const wordsOf = (path) => {
    const text = execFileSync(pdftotext, [path, '-'], { encoding: 'utf8', maxBuffer: 1 << 24 });
    return text.trim() ? text.trim().split(/\s+/).length : 0;
  };
  const totalWords = wordsOf(join(home, 'six-pages.pdf'));
  if (totalWords !== 384) throw new Error(`The made-up PDF has ${totalWords} words, expected 384`);

  ({ server, request } = await startHarness(
    join(root, 'target', profile, 'ff-harness'),
    join(root, 'apps/desktop/dist'),
    join(home, 'state'),
    4891,
  ));

  const preview = async (session, settings) => {
    const r = await call('preview', {
      session,
      steps: [{ op: 'adjust', settings }],
      max: 2560,
      extras: [],
    });
    if (!(r instanceof Uint8Array) || r.length < 20) throw new Error('Preview returned no pixels');
    const h = new DataView(r.buffer, r.byteOffset, 20);
    const width = h.getUint32(0, true);
    const height = h.getUint32(4, true);
    const warnings = h.getUint32(16, true);
    if (width !== 2560 || height !== 1920 || r.length !== 20 + warnings + width * height * 4)
      throw new Error('Preview returned unexpected pixels');
    JSON.parse(new TextDecoder().decode(r.subarray(20, 20 + warnings)));
  };
  // Each run moves the exposure slider a little, as a person does.
  const previewRuns = async (session, base) => {
    const times = [];
    for (let i = 0; i < 5; i++) {
      const settings = { ...base, exposure: 0.5 + 0.05 * i };
      times.push(await timed(() => preview(session, settings)));
    }
    return median(times);
  };

  const photo = await pick('photo.jpg');
  const image = await call('open', { handle: photo.handle });
  await preview(image.session, { exposure: 0.25 });
  add('Photo preview at 2560 px, exposure only', `${Math.round(await previewRuns(image.session, {}))} ms`);
  add(
    'Photo preview at 2560 px, exposure + sharpen + reduce noise',
    `${Math.round(await previewRuns(image.session, { sharpen: 50, denoise: 50 }))} ms`,
  );
  add('Auto adjust on a 12 MP photo', `${Math.round(await best(5, () => call('autoAdjust', { session: image.session })))} ms`);
  await call('close', { session: image.session });

  const run = async (name, steps) => {
    const f = await pick(name);
    const request = { schema: 1, inputs: [{ handle: f.handle, revision: f.revision }], steps };
    const job = await call('start', { request });
    for (;;) {
      const r = await call('snapshot', { job });
      if (['completed', 'failed', 'cancelled'].includes(r.state)) {
        if (r.state !== 'completed') throw new Error(`Measurement job ${r.state}`);
        const facts = r.items?.[0]?.outputs?.[0]?.facts;
        if (!facts?.bytes) throw new Error('The measurement job wrote no output');
        return facts;
      }
      await sleep(10);
    }
  };
  add('12 MP photo to PNG', s(await best(5, () => run('photo.jpg', [{ op: 'encode', format: 'png' }]))));
  add(
    '20 seconds of 1080p to 720p',
    s(await best(5, () => run('clip.mp4', [{ op: 'media', format: 'mp4', settings: { height: 720, preset: 'high' } }]))),
  );
  add(
    'Remove an object from a 12 MP photo',
    s(
      await best(3, () =>
        run('photo.jpg', [
          {
            op: 'remove-object',
            strokes: [
              {
                keep: false,
                width: 0.08,
                points: [
                  { x: 0.35, y: 0.45 },
                  { x: 0.65, y: 0.55 },
                ],
              },
            ],
            soft: 20,
          },
        ]),
      ),
    ),
  );

  const filmInputs = [];
  for (let i = 0; i < 5; i++) {
    const f = await pick(`clip-${i}.mp4`);
    filmInputs.push({ handle: f.handle, revision: f.revision });
  }
  const runFilm = async () => {
    const request = {
      schema: 1,
      inputs: filmInputs,
      steps: [
        {
          op: 'make-film',
          film: {
            version: 1,
            width: 1280,
            height: 720,
            fps: 25,
            clips: filmInputs.map((_, i) => ({
              input: i,
              from: 0,
              to: 2000,
              speed: 1,
              volume: 1,
              muted: false,
              deshake: false,
              look: {},
              crop: null,
              fit: 'contain',
              cropPosition: 'center',
              turn: 0,
              into: { kind: 'none', seconds: 0 },
            })),
            titles: [],
            overlays: [],
            sounds: [],
            subtitles: [],
            loud: false,
          },
          format: 'mp4',
          quality: null,
          maxBytes: null,
        },
      ],
    };
    const job = await call('start', { request });
    for (;;) {
      const r = await call('snapshot', { job });
      if (['completed', 'failed', 'cancelled'].includes(r.state)) {
        if (r.state !== 'completed') throw new Error(`Measurement job ${r.state}`);
        const facts = r.items?.[0]?.outputs?.[0]?.facts;
        if (!facts?.bytes) throw new Error('The measurement job wrote no output');
        return facts;
      }
      await sleep(10);
    }
  };
  add('Film of five clips (5 x 2 s, 720p) to MP4', s(await best(3, () => runFilm())));

  const pdf = await pick('six-pages.pdf');
  const finder = await call('open', { handle: pdf.handle });
  const hits = await call('search', {
    session: finder.session,
    text: 'SECRET',
    matchCase: false,
    wholeWord: false,
  });
  await call('close', { session: finder.session });
  const marks = hits.flatMap((h) => h.areas.map((area) => ({ page: h.page, area })));
  if (marks.length !== 1 || marks[0].page !== 0)
    throw new Error(`The made-up PDF has ${marks.length} marks on page 1, expected one`);

  const redactTimes = [];
  const redactSizes = [];
  const redactWords = [];
  for (let i = 0; i < 5; i++) {
    const opened = await call('open', { handle: pdf.handle });
    const name = `redacted-${i}.pdf`;
    const out = join(home, name);
    await post('/shell', [out]);
    const grant = await call('pickSave', { name });
    if (!grant?.grant) throw new Error('No save destination for the redacted copy');
    let size = 0;
    redactTimes.push(
      await timed(async () => {
        await call('edit', {
          session: opened.session,
          op: {
            op: 'redact',
            marks,
            dpi: 200,
            colour: '#000000',
            mustNotContain: ['SECRET'],
          },
          extras: [],
        });
        await call('saveSession', {
          session: opened.session,
          grant: grant.grant,
          replaceOriginal: false,
        });
        size = statSync(out).size;
      }),
    );
    await call('close', { session: opened.session });
    redactSizes.push(size);
    redactWords.push(wordsOf(out));
  }
  add(
    'Redact one area on page 1 of a 6-page PDF',
    `${s(median(redactTimes))}, ${Math.round(median(redactSizes) / 1024)} KB, ${median(redactWords)} of ${totalWords} words left`,
  );

  console.log(
    `Measured with ${profile} binaries on ${cpus().length} × ${cpus()[0].model.trim()}, ${Math.round(totalmem() / 2 ** 30)} GiB, ${process.platform} ${process.arch}.\n`,
  );
  console.log(`| Measurement | Result |\n| --- | --- |\n${rows.join('\n')}`);
} finally {
  server?.kill();
  rmSync(home, { recursive: true, force: true });
}
