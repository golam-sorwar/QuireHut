#!/usr/bin/env node
// Checks built package and asset sizes against packaging/size-baseline.json.
// Enforce the budget on each download as well as the total. Show which files grew.
import { createHash } from 'node:crypto';
import { createReadStream, existsSync, lstatSync, mkdirSync, readdirSync, readFileSync, appendFileSync, writeFileSync } from 'node:fs';
import { basename, dirname, join, relative, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';

export const DEFAULT_MAX_GROWTH_BYTES = 3 * 1024 * 1024;
const MAX_INSTALLER_GROWTH_BYTES = 3_000_000;
const isDownload = (file) => /\.(?:exe|deb|appimage|dmg|tar\.gz)$/i.test(file);
// Check the output of collect.mjs, before updater archives and signatures are added.
// A new installer may be absent from both the last release and an incomplete build.
const installerSuffixes = new Map([
  ['linux-x64', ['.AppImage', '.deb', '-setup.tar.gz']],
  ['macos-apple-silicon', ['.dmg']],
  ['macos-intel', ['.dmg']],
  ['windows-x64', ['-setup.exe', '-standard-setup.exe']],
]);
const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..');
const DEFAULT_BASELINE = join(ROOT, 'packaging/size-baseline.json');
const DEFAULT_GROWTH_FILE = join(ROOT, 'packaging/size-growth.json');
const DEFAULT_DIR = join(ROOT, 'apps/desktop/dist');
const DEFAULT_TARGET = 'desktop-dist';
const DEFAULT_BASE_COMMIT = '8de35da';

export function formatMiB(bytes) {
  return `${(bytes / (1024 * 1024)).toFixed(2)} MiB`;
}

export function formatSignedBytes(delta) {
  const sign = delta >= 0 ? '+' : '-';
  return `${sign}${Math.abs(delta)} B (${sign}${formatMiB(Math.abs(delta))})`;
}

/** Measures regular files under a directory or single file without following symlinks. */
export function measurePath(targetPath) {
  const full = resolve(targetPath);
  if (!existsSync(full)) {
    throw new Error(`Path does not exist: ${targetPath}`);
  }
  const rootStat = lstatSync(full);
  if (rootStat.isFile()) {
    const name = basename(full);
    return {
      totalBytes: rootStat.size,
      fileCount: 1,
      parts: { [name]: rootStat.size },
      files: { [name]: rootStat.size },
    };
  }
  if (!rootStat.isDirectory()) {
    throw new Error(`Path is neither a regular file nor a directory: ${targetPath}`);
  }

  const fileEntries = [];
  const partTotals = new Map();

  function walk(dir, topPart) {
    const entries = readdirSync(dir, { withFileTypes: true }).sort((a, b) => a.name.localeCompare(b.name));
    for (const entry of entries) {
      const entryPath = join(dir, entry.name);
      const partName = topPart ?? entry.name;
      // Symlinks are skipped so macOS framework aliases are never double-counted or looped.
      if (entry.isSymbolicLink()) continue;
      if (entry.isDirectory()) {
        if (!partTotals.has(partName)) partTotals.set(partName, 0);
        walk(entryPath, partName);
      } else if (entry.isFile()) {
        const size = lstatSync(entryPath).size;
        const rel = relative(full, entryPath).split(sep).join('/');
        fileEntries.push([rel, size]);
        partTotals.set(partName, (partTotals.get(partName) ?? 0) + size);
      }
    }
  }

  walk(full, null);
  fileEntries.sort((a, b) => a[0].localeCompare(b[0]));

  const files = {};
  let totalBytes = 0;
  for (const [rel, size] of fileEntries) {
    files[rel] = size;
    totalBytes += size;
  }

  const parts = {};
  for (const [name, size] of [...partTotals.entries()].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]))) {
    parts[name] = size;
  }

  return {
    totalBytes,
    fileCount: fileEntries.length,
    parts,
    files,
  };
}

/** Report byte-identical shared libraries under the installed app, ignoring aliases. */
export async function duplicateLibraries(folder) {
  const groups = new Map(), seen = new Set(), copies = [];
  for (const [file, size] of Object.entries(measurePath(folder).files)) {
    if (!size || !/\.(?:dll|dylib|so(?:\.\d+)*)$/i.test(file)) continue;
    const { dev, ino } = lstatSync(join(folder, file), { bigint: true });
    const id = `${dev}/${ino}`;
    if (ino && seen.has(id)) continue;
    seen.add(id);
    if (!groups.has(size)) groups.set(size, []);
    groups.get(size).push(file);
  }
  for (const [bytes, files] of groups) {
    if (files.length === 1) continue;
    const hashes = new Map();
    for (const file of files) {
      const hash = createHash('sha256');
      for await (const chunk of createReadStream(join(folder, file))) hash.update(chunk);
      const digest = hash.digest('hex');
      if (hashes.has(digest)) copies.push({ original: hashes.get(digest), file, bytes });
      else hashes.set(digest, file);
    }
  }
  return copies;
}

/** Normalises Vite-style content-hashed asset names (e.g. index-Ab12_Cd3.js) for rename matching. */
function hashedStemKey(relPath) {
  const m = /^(.*)-[A-Za-z0-9_-]{8}(\.[A-Za-z0-9.]+)$/.exec(relPath);
  return m ? `${m[1]}${m[2]}` : null;
}

/** Computes new or grown files sorted by largest positive byte growth first. */
export function findFileGrowth(currentFiles, baselineFiles = {}) {
  const growth = [];
  const matchedBaseline = new Set();
  const unmatchedCurrent = [];

  for (const [file, currentBytes] of Object.entries(currentFiles)) {
    if (Object.hasOwn(baselineFiles, file)) {
      matchedBaseline.add(file);
      const previousBytes = baselineFiles[file];
      const deltaBytes = currentBytes - previousBytes;
      if (deltaBytes > 0) {
        growth.push({ file, status: 'grown', previousBytes, currentBytes, deltaBytes });
      }
    } else {
      unmatchedCurrent.push([file, currentBytes]);
    }
  }

  const removedByStem = new Map();
  for (const [file, previousBytes] of Object.entries(baselineFiles)) {
    if (matchedBaseline.has(file)) continue;
    const stem = hashedStemKey(file);
    if (!stem) continue;
    const list = removedByStem.get(stem) ?? [];
    list.push([file, previousBytes]);
    removedByStem.set(stem, list);
  }

  const addedByStem = new Map();
  for (const [file] of unmatchedCurrent) {
    const stem = hashedStemKey(file);
    if (!stem) continue;
    addedByStem.set(stem, (addedByStem.get(stem) ?? 0) + 1);
  }

  for (const [file, currentBytes] of unmatchedCurrent) {
    const stem = hashedStemKey(file);
    const candidates = stem && addedByStem.get(stem) === 1 ? removedByStem.get(stem) : null;
    if (candidates && candidates.length === 1) {
      const previousBytes = candidates[0][1];
      const deltaBytes = currentBytes - previousBytes;
      if (deltaBytes > 0) {
        growth.push({ file, status: 'grown', previousBytes, currentBytes, deltaBytes });
      }
    } else if (currentBytes > 0) {
      growth.push({ file, status: 'new', previousBytes: 0, currentBytes, deltaBytes: currentBytes });
    }
  }

  growth.sort((a, b) => b.deltaBytes - a.deltaBytes || a.file.localeCompare(b.file));
  return growth;
}

export function resolveReason({ cliReason, growthFilePath, explicitGrowthFile, baselineDoc, baselineTarget, target }) {
  if (typeof cliReason === 'string' && cliReason.trim()) {
    return { reason: cliReason.trim(), source: '--reason' };
  }
  if (growthFilePath && existsSync(growthFilePath)) {
    const raw = JSON.parse(readFileSync(growthFilePath, 'utf8'));
    const entry = raw?.targets?.[target] ?? raw?.[target] ?? raw;
    const text = typeof entry === 'string' ? entry : entry?.reason;
    if (typeof text === 'string' && text.trim()) {
      return { reason: text.trim(), source: growthFilePath };
    }
  } else if (explicitGrowthFile) {
    throw new Error(`Growth reason file not found: ${growthFilePath}`);
  }
  const targetReason = baselineTarget?.reason;
  if (typeof targetReason === 'string' && targetReason.trim()) {
    return { reason: targetReason.trim(), source: 'baseline' };
  }
  const docReason = baselineDoc?.reason;
  if (typeof docReason === 'string' && docReason.trim()) {
    return { reason: docReason.trim(), source: 'baseline' };
  }
  return null;
}

export function compareMeasurement({ target, current, baselineEntry, maxGrowthBytes = DEFAULT_MAX_GROWTH_BYTES, reasonInfo = null }) {
  const downloads = new Set((installerSuffixes.get(target) ?? []).map((suffix) => `QuireHut-${target}${suffix}`));
  for (const file of [...Object.keys(current.files), ...Object.keys(baselineEntry.files ?? {})]) {
    if (isDownload(file)) downloads.add(file);
  }
  for (const file of downloads) {
    if (!current.files[file]) throw new Error(`Missing or empty installer: ${file}`);
    const bytes = baselineEntry.files?.[file];
    if (!Number.isSafeInteger(bytes) || bytes <= 0) throw new Error(`Missing or invalid installer baseline: ${file}`);
  }
  const baselineTotal = baselineEntry.totalBytes;
  if (downloads.size) {
    const sum = Object.values(baselineEntry.files).reduce((total, bytes) => total + bytes, 0);
    if (!Number.isSafeInteger(baselineTotal) || baselineTotal !== sum) throw new Error(`Invalid baseline total for ${target}`);
    if (!Number.isSafeInteger(maxGrowthBytes) || maxGrowthBytes < 0) throw new Error(`Invalid growth limit for ${target}`);
    maxGrowthBytes = Math.min(maxGrowthBytes, MAX_INSTALLER_GROWTH_BYTES);
  }
  const deltaBytes = current.totalBytes - baselineTotal;
  const fileGrowth = findFileGrowth(current.files, baselineEntry.files ?? {});
  const download = fileGrowth.find(({ file, deltaBytes }) => downloads.has(file) && deltaBytes > maxGrowthBytes);
  const exceedsLimit = deltaBytes > maxGrowthBytes || Boolean(download);
  const approved = exceedsLimit && Boolean(reasonInfo?.reason);
  const passed = !exceedsLimit || approved;

  const partNames = new Set([...Object.keys(current.parts), ...Object.keys(baselineEntry.parts ?? {})]);
  const partRows = [...partNames]
    .map((name) => {
      const currentBytes = current.parts[name] ?? 0;
      const previousBytes = baselineEntry.parts?.[name] ?? 0;
      return { name, currentBytes, previousBytes, deltaBytes: currentBytes - previousBytes };
    })
    .sort((a, b) => b.currentBytes - a.currentBytes || b.deltaBytes - a.deltaBytes || a.name.localeCompare(b.name));

  return {
    download,
    passed,
    exceedsLimit,
    approved,
    baselineTotal,
    currentTotal: current.totalBytes,
    deltaBytes,
    maxGrowthBytes,
    reasonInfo,
    partRows,
    fileGrowth,
  };
}

function renderPartsTable(partRows, totalBytes, baselineTotal, hasBaseline) {
  const nameWidth = Math.max(12, ...partRows.map((r) => r.name.length), 'Total'.length);
  const header = hasBaseline
    ? `${'Part'.padEnd(nameWidth)}  ${'Bytes'.padStart(12)}  ${'MiB'.padStart(10)}  Delta`
    : `${'Part'.padEnd(nameWidth)}  ${'Bytes'.padStart(12)}  ${'MiB'.padStart(10)}`;
  const divider = '-'.repeat(header.length + (hasBaseline ? 22 : 0));
  const lines = [header, divider];
  for (const row of partRows) {
    const base = `${row.name.padEnd(nameWidth)}  ${String(row.currentBytes).padStart(12)}  ${formatMiB(row.currentBytes).padStart(10)}`;
    lines.push(hasBaseline ? `${base}  ${formatSignedBytes(row.deltaBytes)}` : base);
  }
  lines.push(divider);
  const totalBase = `${'Total'.padEnd(nameWidth)}  ${String(totalBytes).padStart(12)}  ${formatMiB(totalBytes).padStart(10)}`;
  lines.push(hasBaseline ? `${totalBase}  ${formatSignedBytes(totalBytes - baselineTotal)}` : totalBase);
  return lines.join('\n');
}

function renderMarkdownSummary({ target, displayDir, partRows, totalBytes, baselineTotal, hasBaseline, statusText }) {
  const lines = [
    `### Size guard: \`${target}\``,
    `- Inspected: \`${displayDir}\``,
    `- Status: ${statusText}`,
    '',
    hasBaseline
      ? '| Part | Bytes | MiB | Delta |'
      : '| Part | Bytes | MiB |',
    hasBaseline
      ? '| --- | ---: | ---: | ---: |'
      : '| --- | ---: | ---: |',
  ];
  for (const row of partRows) {
    lines.push(
      hasBaseline
        ? `| \`${row.name}\` | ${row.currentBytes} | ${formatMiB(row.currentBytes)} | ${formatSignedBytes(row.deltaBytes)} |`
        : `| \`${row.name}\` | ${row.currentBytes} | ${formatMiB(row.currentBytes)} |`,
    );
  }
  lines.push(
    hasBaseline
      ? `| **Total** | **${totalBytes}** | **${formatMiB(totalBytes)}** | **${formatSignedBytes(totalBytes - baselineTotal)}** |`
      : `| **Total** | **${totalBytes}** | **${formatMiB(totalBytes)}** |`,
  );
  lines.push('');
  return lines.join('\n');
}

function printHelp() {
  console.log(`Usage: node scripts/size-guard.mjs [options]

Inspects a directory or built package, lists each part in bytes and MiB,
and checks growth against its baseline. Installers must have matching sizes
on record. Each installer and their total may grow by at most 3,000,000 bytes
without a written reason.

Options:
  --dir <path>               Directory or file to measure (default: apps/desktop/dist)
  --package <path>           Alias for --dir when inspecting a built package or bundle folder
  --target <name>            Baseline target key (default: desktop-dist for default dir)
  --baseline <path>          Baseline manifest JSON (default: packaging/size-baseline.json)
  --growth-file <path>       Optional JSON file containing written growth reasons
  --max-growth-bytes <n>     Allowed unapproved growth in bytes (default: ${DEFAULT_MAX_GROWTH_BYTES})
  --max-growth-mib <n>       Allowed unapproved growth in MiB (default: 3)
  --reason "<why>"           Written reason allowing growth above the limit
  --update                   Measure the target and record/update it in the baseline JSON
  --allow-missing-baseline   Report only when a non-installer target has no baseline
  --all-files                List every individual file in addition to top-level parts
  --summary                  Append a Markdown size table to GITHUB_STEP_SUMMARY when set
  -h, --help                 Show this help text`);
}

function parseArgs(argv) {
  const opts = {
    dir: null,
    target: null,
    baseline: DEFAULT_BASELINE,
    growthFile: DEFAULT_GROWTH_FILE,
    explicitGrowthFile: false,
    maxGrowthBytes: null,
    reason: null,
    update: false,
    allowMissingBaseline: false,
    allFiles: false,
    summary: false,
    help: false,
  };

  const requireValue = (flag, i) => {
    const val = argv[i + 1];
    if (val === undefined || val.startsWith('--')) {
      throw new Error(`Missing value for ${flag}`);
    }
    return val;
  };

  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (arg === '-h' || arg === '--help') {
      opts.help = true;
    } else if (arg === '--dir' || arg === '--package') {
      opts.dir = requireValue(arg, i);
      i++;
    } else if (arg === '--target') {
      opts.target = requireValue(arg, i);
      i++;
    } else if (arg === '--baseline') {
      opts.baseline = requireValue(arg, i);
      i++;
    } else if (arg === '--growth-file') {
      opts.growthFile = requireValue(arg, i);
      opts.explicitGrowthFile = true;
      i++;
    } else if (arg === '--max-growth-bytes') {
      const n = Number(requireValue(arg, i));
      if (!Number.isFinite(n) || n < 0) throw new Error(`Invalid --max-growth-bytes: ${argv[i + 1]}`);
      opts.maxGrowthBytes = Math.floor(n);
      i++;
    } else if (arg === '--max-growth-mib') {
      const n = Number(requireValue(arg, i));
      if (!Number.isFinite(n) || n < 0) throw new Error(`Invalid --max-growth-mib: ${argv[i + 1]}`);
      opts.maxGrowthBytes = Math.floor(n * 1024 * 1024);
      i++;
    } else if (arg === '--reason') {
      opts.reason = requireValue(arg, i);
      i++;
    } else if (arg === '--update') {
      opts.update = true;
    } else if (arg === '--allow-missing-baseline') {
      opts.allowMissingBaseline = true;
    } else if (arg === '--all-files') {
      opts.allFiles = true;
    } else if (arg === '--summary') {
      opts.summary = true;
    } else if (!arg.startsWith('-') && !opts.dir) {
      opts.dir = arg;
    } else {
      throw new Error(`Unknown option: ${arg}`);
    }
  }
  return opts;
}

function chooseTargetName(opts, baselineDoc, inspectedPath) {
  if (opts.target) return opts.target;
  if (!opts.dir) return DEFAULT_TARGET;
  const targets = baselineDoc?.targets;
  if (targets && typeof targets === 'object') {
    const base = basename(resolve(inspectedPath));
    if (Object.hasOwn(targets, base)) return base;
    if (Object.hasOwn(targets, 'default')) return 'default';
    const keys = Object.keys(targets);
    if (keys.length === 1) return keys[0];
  }
  return basename(resolve(inspectedPath)) || 'default';
}

function toDisplayPath(p) {
  const rel = relative(ROOT, resolve(p)).split(sep).join('/');
  return rel && !rel.startsWith('..') ? rel : p;
}

function readBaselineDoc(baselinePath) {
  if (!existsSync(baselinePath)) return null;
  return JSON.parse(readFileSync(baselinePath, 'utf8'));
}

function getBaselineEntry(baselineDoc, target) {
  if (!baselineDoc || typeof baselineDoc !== 'object') return null;
  if (baselineDoc.targets && typeof baselineDoc.targets === 'object') {
    return baselineDoc.targets[target] ?? null;
  }
  if (typeof baselineDoc.totalBytes === 'number') {
    return baselineDoc;
  }
  return null;
}

function main() {
  let opts;
  try {
    opts = parseArgs(process.argv.slice(2));
  } catch (err) {
    console.error(`Error: ${err.message}\nRun with --help for usage.`);
    process.exit(1);
  }

  if (opts.help) {
    printHelp();
    process.exit(0);
  }

  const inspectedPath = opts.dir ?? DEFAULT_DIR;
  const displayDir = toDisplayPath(inspectedPath);
  const baselinePath = resolve(opts.baseline);
  let baselineDoc;
  try {
    baselineDoc = readBaselineDoc(baselinePath);
  } catch (err) {
    console.error(`Error reading baseline ${opts.baseline}: ${err.message}`);
    process.exit(1);
  }

  const target = chooseTargetName(opts, baselineDoc, inspectedPath);
  let current;
  try {
    current = measurePath(inspectedPath);
  } catch (err) {
    console.error(`Error: ${err.message}`);
    process.exit(1);
  }

  if (opts.update) {
    const doc = baselineDoc && typeof baselineDoc === 'object' && baselineDoc.targets
      ? { ...baselineDoc, targets: { ...baselineDoc.targets } }
      : {
          schema: 1,
          baseCommit: DEFAULT_BASE_COMMIT,
          maxGrowthBytes: opts.maxGrowthBytes ?? DEFAULT_MAX_GROWTH_BYTES,
          targets: {},
        };

    const entry = {
      dir: displayDir,
      totalBytes: current.totalBytes,
      fileCount: current.fileCount,
      parts: current.parts,
      files: current.files,
    };
    if (opts.reason && opts.reason.trim()) {
      entry.reason = opts.reason.trim();
    }
    doc.targets[target] = entry;
    mkdirSync(dirname(baselinePath), { recursive: true });
    writeFileSync(baselinePath, `${JSON.stringify(doc, null, 2)}\n`);

    const rows = Object.entries(current.parts).map(([name, currentBytes]) => ({
      name,
      currentBytes,
      previousBytes: currentBytes,
      deltaBytes: 0,
    }));
    console.log(`Updated size baseline for "${target}" (${displayDir}, ${current.fileCount} files):`);
    console.log(renderPartsTable(rows, current.totalBytes, current.totalBytes, false));
    console.log(`Saved baseline to ${toDisplayPath(baselinePath)}`);
    process.exit(0);
  }

  const baselineEntry = getBaselineEntry(baselineDoc, target);
  if (!baselineEntry) {
    const installer = installerSuffixes.has(target) || Object.keys(current.files).some(isDownload);
    const reportOnly = opts.allowMissingBaseline && !installer;
    const rows = Object.entries(current.parts).map(([name, currentBytes]) => ({
      name,
      currentBytes,
      previousBytes: 0,
      deltaBytes: 0,
    }));
    console.log(`Size breakdown for "${target}" (${displayDir}, ${current.fileCount} files):`);
    console.log(renderPartsTable(rows, current.totalBytes, 0, false));
    if (opts.summary && process.env.GITHUB_STEP_SUMMARY) {
      appendFileSync(
        process.env.GITHUB_STEP_SUMMARY,
        renderMarkdownSummary({
          target,
          displayDir,
          partRows: rows,
          totalBytes: current.totalBytes,
          baselineTotal: 0,
          hasBaseline: false,
          statusText: `${reportOnly ? 'Report only' : 'FAIL'}: no baseline recorded for \`${target}\``,
        }),
      );
    }
    if (reportOnly) {
      console.log(`Note: no baseline recorded for "${target}" in ${toDisplayPath(baselinePath)} yet.`);
      console.log(`Record one with: node scripts/size-guard.mjs --dir ${displayDir} --target ${target} --update`);
      process.exit(0);
    }
    console.error(`Error: no baseline recorded for "${target}" in ${toDisplayPath(baselinePath)}.`);
    if (!installer) console.error(`Run with --update to record a baseline.`);
    process.exit(1);
  }

  const maxGrowthBytes = opts.maxGrowthBytes ?? baselineDoc?.maxGrowthBytes ?? DEFAULT_MAX_GROWTH_BYTES;
  let result;
  try {
    const reasonInfo = resolveReason({
      cliReason: opts.reason,
      growthFilePath: opts.growthFile,
      explicitGrowthFile: opts.explicitGrowthFile,
      baselineDoc,
      baselineTarget: baselineEntry,
      target,
    });
    result = compareMeasurement({ target, current, baselineEntry, maxGrowthBytes, reasonInfo });
  } catch (err) {
    console.error(`Error: ${err.message}`);
    if (opts.summary && process.env.GITHUB_STEP_SUMMARY) {
      appendFileSync(process.env.GITHUB_STEP_SUMMARY, `### Size guard: \`${target}\`\n- Status: FAIL: ${err.message}\n`);
    }
    process.exit(1);
  }

  console.log(`Size check for "${target}" (${displayDir}, ${current.fileCount} files):`);
  console.log(
    `Baseline: ${result.baselineTotal} B (${formatMiB(result.baselineTotal)}) | Current: ${result.currentTotal} B (${formatMiB(result.currentTotal)}) | Delta: ${formatSignedBytes(result.deltaBytes)} | Limit: +${result.maxGrowthBytes} B (+${formatMiB(result.maxGrowthBytes)})`,
  );
  console.log(renderPartsTable(result.partRows, result.currentTotal, result.baselineTotal, true));

  if (opts.allFiles) {
    console.log('\nAll files (largest first):');
    const sorted = Object.entries(current.files).sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]));
    for (const [file, bytes] of sorted) {
      console.log(`  - ${file}: ${bytes} B (${formatMiB(bytes)})`);
    }
  }

  let statusText;
  if (result.approved) {
    statusText = `PASS (approved growth over ${formatMiB(result.maxGrowthBytes)}): ${result.reasonInfo.reason}`;
    console.log(`\nPASS: growth exceeds ${formatMiB(result.maxGrowthBytes)}, approved with reason (${result.reasonInfo.source}): ${result.reasonInfo.reason}`);
    if (result.fileGrowth.length) {
      console.log('New or grown files (largest growth first):');
      for (const item of result.fileGrowth.slice(0, 20)) {
        console.log(
          `  - ${item.file} (${item.status}: ${formatSignedBytes(item.deltaBytes)}, now ${item.currentBytes} B / ${formatMiB(item.currentBytes)})`,
        );
      }
    }
  } else if (result.passed) {
    statusText = `PASS (within +${formatMiB(result.maxGrowthBytes)} limit)`;
    console.log(`\nPASS: total size change ${formatSignedBytes(result.deltaBytes)} is within the +${formatMiB(result.maxGrowthBytes)} limit.`);
  } else {
    const culprit = result.download?.file ?? target;
    const growth = formatSignedBytes(result.download?.deltaBytes ?? result.deltaBytes);
    statusText = `FAIL (${culprit} grew by ${growth} without a written reason)`;
    console.error(
      `\nFAIL: "${culprit}" grew by ${growth}, exceeding the +${result.maxGrowthBytes} B (+${formatMiB(result.maxGrowthBytes)}) limit without a written reason.`,
    );
    if (result.fileGrowth.length) {
      console.error('New or grown files (largest growth first):');
      for (const item of result.fileGrowth) {
        console.error(
          `  - ${item.file} (${item.status}: ${formatSignedBytes(item.deltaBytes)}, now ${item.currentBytes} B / ${formatMiB(item.currentBytes)})`,
        );
      }
    }
    console.error('Remove stray files, or supply a written reason with --reason "<why>" or packaging/size-growth.json.');
  }

  if (opts.summary && process.env.GITHUB_STEP_SUMMARY) {
    appendFileSync(
      process.env.GITHUB_STEP_SUMMARY,
      renderMarkdownSummary({
        target,
        displayDir,
        partRows: result.partRows,
        totalBytes: result.currentTotal,
        baselineTotal: result.baselineTotal,
        hasBaseline: true,
        statusText,
      }),
    );
  }

  process.exit(result.passed ? 0 : 1);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main();
}
