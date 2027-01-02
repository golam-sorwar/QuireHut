#!/usr/bin/env node
// Exercises local tool families. Only a network trace can rule out short-lived connection attempts.
// Usage: node scripts/test-offline.mjs [--cli /path/to/quirehut-cli] [--harness /path/to/ff-harness]
import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { pathToFileURL, fileURLToPath } from 'node:url';
import { startHarness } from '../tests/ui/harness.mjs';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const exe = process.platform === 'win32' ? '.exe' : '';
const profile = process.env.FF_PROFILE ?? 'debug';

function argValue(flag) {
  const i = process.argv.indexOf(flag);
  return i >= 0 ? process.argv[i + 1] : undefined;
}

// These paths are read only when the script runs, not when another test imports the reading helpers.
const cli = argValue('--cli') ?? join(root, 'target', profile, `quirehut-cli${exe}`);
const harness = argValue('--harness') ?? join(root, 'target', profile, `ff-harness${exe}`);
const dist = join(root, 'apps/desktop/dist');
const invoked = process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href;

// On macOS, deny all non-loopback network access via Apple Seatbelt sandbox.
const macProfile = [
  '(version 1)',
  '(allow default)',
  '(deny network-outbound (remote ip "*:*"))',
  '(allow network-outbound (remote ip "localhost:*"))',
].join('\n');

const offlineEnv = {
  ...process.env,
  HTTP_PROXY: 'http://127.0.0.1:9',
  HTTPS_PROXY: 'http://127.0.0.1:9',
  ALL_PROXY: 'http://127.0.0.1:9',
  NO_PROXY: '127.0.0.1,localhost,::1',
};

// On Linux, isolate in a network namespace without external interfaces when permitted.
let hasUnshareNet = false;
function enterOfflineNamespace() {
  if (process.platform !== 'linux') return;
  // A Linux worker disables dumping, which also hides its descriptors from ordinary lsof.
  // Keep the observer and harness in a private user namespace, without host privileges.
  if (process.getuid() !== 0 && spawnSync('unshare', ['-r', 'true']).status === 0) {
    const run = spawnSync('unshare', ['-r', process.execPath, ...process.argv.slice(1)], { stdio: 'inherit' });
    if (run.error) throw run.error;
    process.exit(run.status ?? 1);
  }
  hasUnshareNet = spawnSync('unshare', ['-rn', 'true']).status === 0;
}

function runOffline(bin, args, cwd, useMacSandbox = false) {
  if (hasUnshareNet) {
    return execFileSync('unshare', ['-rn', bin, ...args], { cwd, env: offlineEnv, encoding: 'utf8' });
  }
  if (useMacSandbox && process.platform === 'darwin' && existsSync('/usr/bin/sandbox-exec')) {
    return execFileSync('/usr/bin/sandbox-exec', ['-p', macProfile, bin, ...args], {
      cwd,
      env: offlineEnv,
      encoding: 'utf8',
    });
  }
  return execFileSync(bin, args, { cwd, env: offlineEnv, encoding: 'utf8' });
}

// These snapshots cover the harness and its descendants, not short-lived attempts between checks.
function windowsListeners(rootPid) {
  // Query only the test process tree. An unavailable provider must fail the check.
  const output = execFileSync('powershell', ['-NoProfile', '-NonInteractive', '-Command', `
    $ErrorActionPreference = 'Stop'
    $processes = Get-CimInstance Win32_Process -Property ProcessId,ParentProcessId,CreationDate,Name |
      Where-Object { $_.ProcessId -ne $PID }
    $family = @($processes | Where-Object { $_.ProcessId -eq ${rootPid} })
    if (!$family) { throw 'Harness process not found' }
    for ($i = 0; $i -lt $family.Count; $i++) {
      $parent = $family[$i]
      foreach ($child in $processes) {
        # A surviving child of an older process can point at a reused PID.
        if ($child.ParentProcessId -eq $parent.ProcessId -and $child.CreationDate -ge $parent.CreationDate -and
            $child.ProcessId -notin $family.ProcessId) { $family += $child }
      }
    }
    if ('quirehut-worker.exe' -notin $family.Name) { throw 'Expected a live worker' }
    $tree = $family.ProcessId
    $udp = Get-NetUDPEndpoint | Where-Object { $_.OwningProcess -in $tree }
    if ($udp) { throw 'Unexpected UDP socket' }
    Get-NetTCPConnection | Where-Object { $_.OwningProcess -in $tree } | ForEach-Object {
      if ($_.State -eq 'Listen') {
        $_ | Select-Object OwningProcess,LocalAddress,LocalPort | ConvertTo-Json -Compress
      } elseif ($_.State -ne 'Bound' -and ($_.LocalAddress -notin '127.0.0.1','::1' -or $_.RemoteAddress -notin '127.0.0.1','::1')) {
        throw 'Unexpected non-loopback socket'
      }
    }
  `], { encoding: 'utf8', timeout: 30000 });
  return output.trim().split(/\r?\n/).filter(Boolean).map((line) => {
    const socket = JSON.parse(line);
    return { pid: socket.OwningProcess, name: `${socket.LocalAddress}:${socket.LocalPort}` };
  });
}

// A listed process can end between listing and reading, which makes lsof exit
// with status 1 after printing what it could still read. Status 1 is part of a
// normal reading here; the reading only stands once every living process it
// asked about really appears in that output, so nothing else can hide there.
function readLsof(args, pids) {
  const run = spawnSync('lsof', [...args, '-p', pids.join(',')], { encoding: 'utf8' });
  if (run.error) throw run.error;
  assert.ok(run.status === 0 || run.status === 1, `Could not read the process tree: ${run.stderr}`);
  return run.stdout ?? '';
}

// The same reading as the administrator, for a tree whose descriptors an
// ordinary observer cannot see. Passwordless sudo only, so the check never
// stops to ask for a password.
function readAsAdmin(args, pids) {
  const run = spawnSync('sudo', ['-n', 'lsof', ...args, '-p', pids.join(',')], { encoding: 'utf8' });
  if (run.error) throw run.error;
  assert.ok(run.status === 0 || run.status === 1, `Could not read the process tree as the administrator: ${run.stderr}`);
  return run.stdout ?? '';
}

// A short wait between readings, so a leaving process has time to settle.
function hold(ms) {
  Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, ms);
}

// Answers whether the process can still hold a descriptor. A zombie answers a
// liveness probe, yet has nothing left to inspect, so it counts as ended.
function living(pid) {
  try {
    process.kill(pid, 0);
  } catch {
    return false; // The process has ended and was reaped.
  }
  if (process.platform === 'linux') {
    try {
      const stat = readFileSync(`/proc/${pid}/stat`, 'utf8');
      return stat.slice(stat.lastIndexOf(')') + 2, stat.lastIndexOf(')') + 3) !== 'Z';
    } catch (error) {
      return error.code !== 'ENOENT'; // A vanished process has ended; other failures stay alive.
    }
  }
  const stat = spawnSync('ps', ['-o', 'stat=', '-p', String(pid)], { encoding: 'utf8' });
  return stat.status === 0 && !`${stat.stdout}`.trim().startsWith('Z');
}

// One reading of the worker tree. Reports which of the processes asked about
// have ended since the listing, so the caller can read the tree again. A
// process that stays but cannot be read, or any unexpected socket, fails the
// check at once and is never retried.
//
// A sandboxed worker marks itself nondumpable, which hides its descriptors
// from every observer without the right to inspect them, its owner included.
// A restricted system (Ubuntu 24.04 and newer does this by default) also
// denies the private user namespace that would grant that right, so the
// administrator is the only reader left. Silence about a living worker must
// never pass for a clean tree: read again with sudo, or fail and say how.
function inspectTree(pids) {
  const seenOf = (output) => {
    const seen = new Map();
    for (const group of output.split(/^p/m).slice(1)) {
      const pid = Number(group.slice(0, group.search(/\r|\n|$/)));
      if (Number.isInteger(pid)) seen.set(pid, group.match(/^c(.+)$/m)?.[1] ?? '');
    }
    return seen;
  };
  let elevated = false;
  let seen = seenOf(readLsof(['-nP', '+c', '0', '-a', '-d', '0', '-Fpcf'], pids));
  let missing = pids.filter((pid) => !seen.has(pid));
  if (missing.some(living)) {
    assert.ok(
      spawnSync('sudo', ['-n', 'true'], { stdio: 'ignore' }).status === 0,
      `Cannot inspect descriptors for process ${missing.find(living)}; run the check with passwordless sudo or inside a user namespace`,
    );
    elevated = true;
    seen = seenOf(readAsAdmin(['-nP', '+c', '0', '-a', '-d', '0', '-Fpcf'], pids));
    missing = pids.filter((pid) => !seen.has(pid));
  }
  const stuck = missing.filter((pid) => living(pid));
  assert.ok(stuck.length === 0, `Cannot inspect descriptors for process ${stuck[0]}`);
  const sockets = elevated
    ? readAsAdmin(['-nP', '-a', '-i', '-FpfPnT', '-Ts'], pids)
    : readLsof(['-nP', '-a', '-i', '-FpfPnT', '-Ts'], pids);
  const listeners = [];
  for (const group of sockets.split(/^p/m).slice(1)) {
    const [pid, ...files] = group.split(/^f/m);
    for (const file of files) {
      const name = file.match(/^n(.+)$/m)?.[1];
      assert.ok(name, 'Could not read socket endpoints');
      const endpoints = name.split('->');
      for (const endpoint of endpoints)
        assert.match(endpoint, /^(?:127\.0\.0\.1|\[::1\]):\d+$/, 'Unexpected non-loopback socket');
      if (endpoints.length === 2) continue;
      // A bound datagram socket is not the harness listener either.
      assert.ok(/^PTCP$/m.test(file) && /^TST=LISTEN$/m.test(file), 'Unexpected unconnected socket');
      listeners.push({ pid: Number(pid), name });
    }
  }
  return { seen, listeners, left: missing };
}

function workerTree(rootPid) {
  const pids = new Set([rootPid]);
  for (const pid of pids) {
    const children = spawnSync('pgrep', ['-P', String(pid)], { encoding: 'utf8' });
    if (children.error) throw children.error;
    if (children.status === 1) continue; // No children.
    assert.equal(children.status, 0, 'Could not enumerate worker processes');
    for (const child of children.stdout.trim().split(/\s+/)) pids.add(Number(child));
  }
  return pids;
}

function unixListeners(rootPid) {
  for (let attempt = 1; attempt <= 5; attempt++) {
    const listed = workerTree(rootPid);
    assert(listed.size > 1, 'Expected a live worker');
    // Processes that have ended, wholly or as zombies, cannot hold a socket.
    // Leave them out instead of failing the check for a finished helper.
    const inspectable = [...listed].filter((pid) => living(pid));
    assert(inspectable.length > 0, 'Expected a live worker');
    const { seen, listeners, left } = inspectTree(inspectable);
    // A living worker must really have been inspected, not just listed.
    assert.ok(
      inspectable.some((pid) => seen.get(pid) === 'quirehut-worker'),
      'Expected a live worker to inspect',
    );
    if (!left.length) return listeners;
    // A helper left while it was being read, so the listing may also have
    // missed a child started in the same moment. List the tree and read
    // everything again; a socket finding above never reaches this line.
    hold(150);
  }
  assert.ok(false, 'The worker tree kept changing while it was read');
}

const listenersFor = process.platform === 'win32' ? windowsListeners : unixListeners;

function assertNoExternalSockets(rootPid, port) {
  const listeners = listenersFor(rootPid);
  const harness = listeners.findIndex(({ pid, name }) => pid === rootPid && name === `127.0.0.1:${port}`);
  assert.notEqual(harness, -1, 'Expected the harness loopback listener');
  listeners.splice(harness, 1);
  assert.deepEqual(listeners, [], 'Unexpected listening sockets');
}

async function main() {
  const work = mkdtempSync(join(tmpdir(), 'qh-offline-'));
const out = (name) => {
  const dir = join(work, 'out', name);
  mkdirSync(dir, { recursive: true });
  return dir;
};

const results = [];
const record = (family, detail) => {
  results.push({ family, detail });
  console.log(`LOCAL OK  ${family.padEnd(18)} ${detail}`);
};

let server;
try {
  // 1. PDF family: inspect, compress, merge
  const pdfA = join(root, 'crates/pdf/tests/made/writer.pdf');
  const pdfB = join(root, 'crates/pdf/tests/made/letter.pdf');
  const inspected = runOffline(cli, ['inspect', pdfA], work);
  assert.match(inspected, /page/i);
  const pdfOut = out('pdf');
  runOffline(cli, ['compress', pdfA, '-o', pdfOut], work);
  runOffline(cli, ['merge', pdfA, pdfB, '-o', pdfOut], work);
  assert.ok(readdirSync(pdfOut).filter((f) => f.endsWith('.pdf')).length >= 2);
  record('PDF', 'inspect, compress, merge');

  // 2. Picture family: convert & resize
  const sampleImg = join(root, 'docs/screenshots/home-light.webp');
  const imgOut = out('picture');
  runOffline(cli, ['convert', '--to', 'png', sampleImg, '-o', imgOut], work);
  assert.ok(readdirSync(imgOut).some((f) => f.endsWith('.png')));
  record('Picture', 'convert WebP to PNG');

  // 3. Scan / OCR family: recognise text from image
  const ocrOut = out('ocr');
  runOffline(cli, ['recognise', sampleImg, '--to', 'text', '-o', ocrOut], work);
  const ocrFiles = readdirSync(ocrOut);
  assert.ok(ocrFiles.length >= 1);
  assert.match(readFileSync(join(ocrOut, ocrFiles[0]), 'utf8'), /PDF/i);
  record('Scan / OCR', 'recognise text offline');
  // The installer job supplies the installed CLI. A development build needs only English.
  if (argValue('--cli')) {
    const greek = out('greek');
    runOffline(cli, ['recognise', join(root, 'tests/fixtures/greek.png'), '--languages', 'ell', '--to', 'text', '-o', greek], work);
    const sentence = readFileSync(join(greek, readdirSync(greek)[0]), 'utf8');
    assert.match(sentence.normalize('NFC'), /άνθρωποι γεννιούνται/, 'the installer could not read a Greek scan');
    record('Scan / OCR', 'recognise Greek offline');
  }

  // 4. Video & sound family (when bundled ffmpeg is available)
  const ffmpegCandidates = [
    join(dirname(cli), `quirehut-ffmpeg${exe}`),
    join(root, 'vendor/ffmpeg', `quirehut-ffmpeg${exe}`),
  ];
  const ffmpeg = ffmpegCandidates.find((p) => existsSync(p));
  if (ffmpeg) {
    const mediaDir = out('media');
    const clip = join(mediaDir, 'clip.mkv');
    writeFileSync(
      join(mediaDir, 'frames.raw'),
      Buffer.from(Uint8Array.from({ length: 160 * 96 * 3 * 12 }, (_, i) => (i >> 4) + (i >> 9))),
    );
    writeFileSync(
      join(mediaDir, 'tone.raw'),
      Buffer.from(Int16Array.from({ length: 24000 }, (_, i) => 8000 * Math.sin((i * 2 * Math.PI * 440) / 48000)).buffer),
    );
    runOffline(
      ffmpeg,
      [
        '-v', 'error', '-nostdin',
        '-f', 'rawvideo', '-pixel_format', 'rgb24', '-video_size', '160x96', '-framerate', '24', '-i', join(mediaDir, 'frames.raw'),
        '-f', 's16le', '-ar', '48000', '-i', join(mediaDir, 'tone.raw'),
        '-c:v', 'mpeg4', '-c:a', 'flac', clip,
      ],
      mediaDir,
      true,
    );
    for (const fmt of ['mp4', 'mp3']) {
      const target = out(`media-${fmt}`);
      const recipe = join(mediaDir, `${fmt}.json`);
      writeFileSync(recipe, JSON.stringify({ version: 1, input: 'media', steps: [{ op: 'media', format: fmt, settings: {} }], output: { name: '{stem}.{ext}' } }));
      runOffline(cli, ['run', '--recipe', recipe, clip, '-o', target], mediaDir);
      assert.ok(readdirSync(target).some((f) => f.endsWith(`.${fmt}`)));
    }
    record('Video & Sound', 'encode MP4 video and MP3 audio');
  } else {
    assert.fail('Build the bundled media tools before running this check.');
  }

  // 5. Markdown family: convert Markdown to PDF
  const mdFile = join(work, 'note.md');
  writeFileSync(mdFile, '# Offline Note\n\nEverything stays on this computer.\n');
  const mdOut = out('markdown');
  const mdRecipe = join(work, 'md-to-pdf.json');
  writeFileSync(
    mdRecipe,
    JSON.stringify({
      version: 1,
      input: 'document',
      steps: [{ op: 'markup-to-pdf', width: 595.28, height: 841.89, margin: 54 }],
      output: { name: '{stem}.pdf' },
    }),
  );
  runOffline(cli, ['run', '--recipe', mdRecipe, mdFile, '-o', mdOut], work);
  assert.ok(readdirSync(mdOut).some((f) => f.endsWith('.pdf')));
  record('Markdown', 'convert Markdown to PDF');

  // 6. Office / CSV to PDF family
  const csvFile = join(work, 'ledger.csv');
  writeFileSync(csvFile, 'Item,Amount\nPaper,12.50\nInk,24.00\n');
  const officeOut = out('office');
  const officeRecipe = join(work, 'office-to-pdf.json');
  writeFileSync(
    officeRecipe,
    JSON.stringify({ version: 1, input: 'document', steps: [{ op: 'office-to-pdf' }], output: { name: '{stem}.pdf' } }),
  );
  runOffline(cli, ['run', '--recipe', officeRecipe, csvFile, '-o', officeOut], work);
  assert.ok(readdirSync(officeOut).some((f) => f.endsWith('.pdf')));
  record('Office / Table', 'convert CSV spreadsheet to PDF');

  // Make minimal Office files locally with the standard library.
  execFileSync(process.platform === 'win32' ? 'python' : 'python3', ['-c', `
from zipfile import ZipFile
ns = 'http://schemas.openxmlformats.org/'
def package(ext, group, file, xml):
    with ZipFile('example.' + ext, 'w') as archive:
        archive.writestr('[Content_Types].xml', f'<Types xmlns="{ns}package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/{file}" ContentType="application/vnd.openxmlformats-officedocument.{group}.main+xml"/></Types>')
        archive.writestr('_rels/.rels', f'<Relationships xmlns="{ns}package/2006/relationships"><Relationship Id="rId1" Type="{ns}officeDocument/2006/relationships/officeDocument" Target="{file}"/></Relationships>')
        archive.writestr(file, xml)
package('docx', 'wordprocessingml.document', 'word/document.xml', f'<w:document xmlns:w="{ns}wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>Local letter</w:t></w:r></w:p></w:body></w:document>')
package('xlsx', 'spreadsheetml.sheet', 'xl/workbook.xml', f'<workbook xmlns="{ns}spreadsheetml/2006/main" xmlns:r="{ns}officeDocument/2006/relationships"><sheets><sheet name="Values" sheetId="1" r:id="rId1"/></sheets></workbook>')
with ZipFile('example.xlsx','a') as book:
    book.writestr('xl/_rels/workbook.xml.rels', f'<Relationships xmlns="{ns}package/2006/relationships"><Relationship Id="rId1" Type="{ns}officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/></Relationships>')
    book.writestr('xl/worksheets/sheet1.xml', f'<worksheet xmlns="{ns}spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1"><v>123</v></c></row></sheetData></worksheet>')
`], { cwd: work });
  for (const format of ['docx', 'xlsx']) {
    const target = out(format);
    runOffline(cli, ['run', '--recipe', officeRecipe, join(work, 'example.' + format), '-o', target], work);
    assert.ok(readdirSync(target).some((file) => file.endsWith('.pdf')));
    record(format, 'convert a generated Office file to PDF');
  }

  // 7. Batch family: run one recipe on multiple files
  const batchOut = out('batch');
  const batchRecipe = join(work, 'batch.json');
  writeFileSync(
    batchRecipe,
    JSON.stringify({ version: 1, input: 'pdf', steps: [{ op: 'compress-pdf', preset: 'lossless' }], output: { name: '{stem}-out.pdf' } }),
  );
  runOffline(cli, ['run', '--recipe', batchRecipe, pdfA, pdfB, '-o', batchOut], work);
  assert.equal(readdirSync(batchOut).filter((f) => f.endsWith('.pdf')).length, 2);
  record('Batch', 'run recipe over multiple PDFs');

  // 8-11. Broker-backed families (first start, Table/Data, Archive, Developer Tools, Test Email) via ff-harness
  assert.ok(existsSync(harness) && existsSync(join(dist, 'index.html')), 'Build the harness and desktop first');
  {
    const port = 4896;
    const worker = join(dirname(cli), `quirehut-worker${exe}`);
    assert.ok(existsSync(worker), 'Worker missing beside the CLI');
    const driver = await startHarness(harness, dist, join(work, 'state'), port, { worker, cwd: work, env: offlineEnv });
    server = driver.server;
    const post = async (path, body) => {
      const r = await driver.request(path, body);
      if (!r.ok) throw new Error(`${path} failed (${r.status})`);
      return r.json();
    };

    // First start without internet: capabilities and default update settings (off)
    const caps = await post('/call', { do: 'capabilities' });
    assert.equal(caps.pdf, true);
    assert.ok(caps.encoders.includes('avif'));
    const prefs = await post('/call', { do: 'settings' });
    assert.equal(prefs.checkUpdates, false);
    assert.equal(prefs.downloadUpdates, false);
    record('First start', 'PDF, encoders, and updates off by default');

    // Data Studio import offline
    await post('/shell', [csvFile]);
    const [pickedCsv] = await post('/call', { do: 'pickFiles', many: false, kinds: [] });
    const imported = await post('/call', {
      do: 'runTool',
      kind: 'data.import',
      handles: [pickedCsv.handle],
      params: { hasHeader: true },
    });
    assert.ok(imported.rows.length >= 2);
    record('Data Studio', 'import CSV table offline');

    // Archive create + list offline
    const zipPath = join(work, 'bundle.zip');
    await post('/shell', [zipPath]);
    const saveGrant = await post('/call', { do: 'pickSave', name: 'bundle.zip' });
    const created = await post('/call', {
      do: 'createArchive',
      handles: [pickedCsv.handle],
      destination: saveGrant.grant,
      format: 'zip',
    });
    assert.equal(created.files, 1);
    await post('/shell', [zipPath]);
    const [pickedZip] = await post('/call', { do: 'pickFiles', many: false, kinds: [], any: true });
    const listed = await post('/call', { do: 'listArchive', handle: pickedZip.handle });
    assert.ok(Array.isArray(listed.entries) && listed.entries.length === 1);
    record('Archives', 'pack and list ZIP offline');

    // Developer Tools offline
    const formatted = await post('/call', {
      do: 'runTool',
      kind: 'devtools.convert',
      handles: [],
      params: { from: 'json', to: 'yaml', text: '{"offline":true,"count":2}' },
    });
    assert.match(String(formatted.output ?? JSON.stringify(formatted)), /offline:\s*true/);
    record('Developer Tools', 'convert JSON to YAML offline');

    // Hold a document open so a viewer worker stays alive even during slow native queries.
    await post('/shell', [pdfA]);
    const [pickedPdf] = await post('/call', { do: 'pickFiles', many: false, kinds: [] });
    const { session } = await post('/call', { do: 'open', handle: pickedPdf.handle });
    // From the driver's perspective the harness is a child, not an exempt root listener.
    assert.deepEqual(listenersFor(process.pid), [{ pid: server.pid, name: `127.0.0.1:${port}` }]);

    // Email Sandbox: loopback only and stopped until asked
    const mail = await post('/call', { do: 'mailWorkspace' });
    assert.ok(Array.isArray(mail.projects));
    for (const view of mail.projects) {
      assert.ok(['127.0.0.1', '::1', 'localhost'].includes(view.project.smtpHost), `Non-loopback SMTP host: ${view.project.smtpHost}`);
      assert.ok(['127.0.0.1', '::1', 'localhost'].includes(view.project.apiHost), `Non-loopback API host: ${view.project.apiHost}`);
      assert.equal(view.status.smtpRunning, false, 'Email Sandbox SMTP must not start before asked');
      assert.equal(view.status.apiRunning, false, 'Email Sandbox API must not start before asked');
    }
    const { project } = await post('/call', { do: 'mailNewProject', name: 'Local test' });
    assertNoExternalSockets(server.pid, port);
    await post('/call', { do: 'mailStartSmtp', project: project.id });
    try {
      const sample = await post('/call', { do: 'mailSendSample', project: project.id, to: 'sample@example.test' });
      assert.equal(sample.accepted, true);
      // The disposable project's SMTP listener must be detected, and it must be the only extra one.
      assert.throws(() => assertNoExternalSockets(server.pid, port), {
        code: 'ERR_ASSERTION',
        actual: [{ pid: server.pid, name: `127.0.0.1:${project.smtpPort}` }],
      });
    } finally {
      await post('/call', { do: 'mailStopSmtp', project: project.id });
    }
    assertNoExternalSockets(server.pid, port);
    await post('/call', { do: 'close', session });
    record('Test Email', 'capture a sample on loopback only');
    record('Listeners', 'checked broker and live worker, detected child and SMTP listeners');
  }

  console.log(`\nLocal checks passed (${results.length} checks). External connection attempts were not counted.`);
} finally {
  // Windows refuses to delete the folder of a program that is still running.
  if (server && server.exitCode === null && server.signalCode === null) {
    const gone = new Promise((ok) => server.once('exit', ok));
    server.kill();
    await gone;
  }
  rmSync(work, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
}
}

// The reading helpers are importable for a focused test; the full check runs only when this file is the program.
if (invoked) {
  assert.ok(existsSync(cli), `Missing CLI binary at ${cli}. Run cargo build first.`);
  enterOfflineNamespace();
  await main();
}

export { living, inspectTree, unixListeners };
