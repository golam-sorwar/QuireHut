#!/usr/bin/env node
// Pure local synthetic measurement helper for Capture & Record logic.
// Uses only Node built-ins (no npm packages, no network, no OS capture APIs).
// Run: node scripts/measure-capture.mjs
import { arch, cpus, platform, release, totalmem } from 'node:os';
import { performance } from 'node:perf_hooks';
import process from 'node:process';

const cpuList = cpus();
const cpuModel = cpuList[0]?.model.trim() || 'Unknown CPU';
const ramGiB = (totalmem() / 2 ** 30).toFixed(1);

function summarize(samples) {
  const sorted = [...samples].sort((a, b) => a - b);
  const mid = Math.floor(sorted.length / 2);
  const median = sorted.length % 2 === 1 ? sorted[mid] : (sorted[mid - 1] + sorted[mid]) / 2;
  const min = sorted[0];
  const max = sorted[sorted.length - 1];
  return { median, min, max, spread: max - min };
}

function bench(warmup, runs, fn) {
  let last;
  for (let i = 0; i < warmup; i++) last = fn();
  const samples = [];
  for (let i = 0; i < runs; i++) {
    const start = performance.now();
    last = fn();
    samples.push(performance.now() - start);
  }
  return { ...summarize(samples), last };
}

function fmtMs(ms) {
  if (ms < 1) return `${ms.toFixed(3)} ms`;
  if (ms < 10) return `${ms.toFixed(2)} ms`;
  return `${ms.toFixed(1)} ms`;
}

// 1. Indexing and filtering 1,000 synthetic capture takes.
const kinds = ['picture', 'video', 'guide', 'audio'];
const tagPool = ['docs', 'bug', 'demo', 'release', 'notes', 'receipt', 'ui', 'review'];
const wordsPool = ['invoice', 'settings', 'export', 'capture', 'shortcut', 'warning', 'privacy', 'timeline'];
const syntheticTakes = Array.from({ length: 1000 }, (_, i) => ({
  id: `take-${String(i + 1).padStart(4, '0')}`,
  kind: kinds[i % kinds.length],
  title: `Capture ${i + 1} ${wordsPool[i % wordsPool.length]}`,
  tags: [tagPool[i % tagPool.length], tagPool[(i * 3) % tagPool.length]],
  favourite: i % 11 === 0,
  createdAt: 1_700_000_000_000 + i * 60_000,
  bytes: 120_000 + (i % 50) * 40_000,
  durationMs: i % 4 === 1 ? 15_000 + (i % 120) * 1000 : 0,
  hasPreview: i % 17 !== 0,
  words: `${wordsPool[i % wordsPool.length]} ${wordsPool[(i + 2) % wordsPool.length]} item ${i + 1}`,
}));

function runTakeIndexAndFilter() {
  const byKind = new Map();
  const byTag = new Map();
  const favourites = [];
  let totalBytes = 0;

  for (const take of syntheticTakes) {
    totalBytes += take.bytes;
    let kindBucket = byKind.get(take.kind);
    if (!kindBucket) {
      kindBucket = [];
      byKind.set(take.kind, kindBucket);
    }
    kindBucket.push(take);

    for (const tag of take.tags) {
      let tagBucket = byTag.get(tag);
      if (!tagBucket) {
        tagBucket = [];
        byTag.set(tag, tagBucket);
      }
      tagBucket.push(take);
    }
    if (take.favourite) favourites.push(take);
  }

  const ordered = [...syntheticTakes].sort((a, b) => b.createdAt - a.createdAt);
  const needle = 'invoice';
  const matched = ordered.filter(
    (take) =>
      take.kind === 'picture' &&
      take.tags.includes('docs') &&
      (take.title.toLowerCase().includes(needle) || take.words.toLowerCase().includes(needle)),
  );
  return { count: ordered.length, matched: matched.length, favourites: favourites.length, totalBytes };
}

// 2. Generating metadata for a 4K preview canvas (scales 1, 1.5, 2).
const TILE_SIZE = 512;
const PREVIEW_WIDTH = 480;
const BASE_WIDTH = 3840;
const BASE_HEIGHT = 2160;
const SCALES = [1, 1.5, 2];

function runPreviewCanvasMetadata() {
  const layouts = [];
  for (const scale of SCALES) {
    const pixelWidth = Math.round(BASE_WIDTH * scale);
    const pixelHeight = Math.round(BASE_HEIGHT * scale);
    const previewHeight = Math.round((BASE_HEIGHT / BASE_WIDTH) * PREVIEW_WIDTH);
    const cols = Math.ceil(pixelWidth / TILE_SIZE);
    const rows = Math.ceil(pixelHeight / TILE_SIZE);
    const tiles = [];
    for (let row = 0; row < rows; row++) {
      const y = row * TILE_SIZE;
      const h = Math.min(TILE_SIZE, pixelHeight - y);
      for (let col = 0; col < cols; col++) {
        const x = col * TILE_SIZE;
        const w = Math.min(TILE_SIZE, pixelWidth - x);
        tiles.push({ x, y, w, h, key: `${scale}:${col}:${row}` });
      }
    }
    const rgbaBytes = pixelWidth * pixelHeight * 4;
    const crop = {
      x: Math.round(pixelWidth * 0.125),
      y: Math.round(pixelHeight * 0.15),
      w: Math.round(pixelWidth * 0.5),
      h: Math.round(pixelHeight * 0.5),
    };
    layouts.push({ scale, pixelWidth, pixelHeight, previewWidth: PREVIEW_WIDTH, previewHeight, rgbaBytes, tiles, crop });
  }
  return layouts.reduce((sum, entry) => sum + entry.tiles.length, 0);
}

// 3. Scroll-stitch row hashes for 20 synthetic frames (600 x 500 RGBA).
const FRAME_COUNT = 20;
const FRAME_WIDTH = 600;
const FRAME_HEIGHT = 500;
const HEADER_ROWS = 48;
const SCROLL_STEP = 180;
const ROW_STRIDE = FRAME_WIDTH * 4;

const syntheticFrames = Array.from({ length: FRAME_COUNT }, (_, frameIndex) => {
  const pixels = new Uint8Array(FRAME_HEIGHT * ROW_STRIDE);
  for (let y = 0; y < FRAME_HEIGHT; y++) {
    const docRow = y < HEADER_ROWS ? y : y + frameIndex * SCROLL_STEP;
    const isFlatGap = y >= HEADER_ROWS && docRow % 420 >= 380;
    const rowStart = y * ROW_STRIDE;
    for (let x = 0; x < FRAME_WIDTH; x++) {
      const p = rowStart + x * 4;
      if (isFlatGap) {
        pixels[p] = 248;
        pixels[p + 1] = 248;
        pixels[p + 2] = 248;
        pixels[p + 3] = 255;
      } else {
        pixels[p] = (docRow * 31 + x * 7) & 0xff;
        pixels[p + 1] = (docRow * 17 + x * 13) & 0xff;
        pixels[p + 2] = (docRow * 5 + x * 29 + (y < HEADER_ROWS ? 90 : 0)) & 0xff;
        pixels[p + 3] = 255;
      }
    }
  }
  return pixels;
});

function hashFrameRows(pixels) {
  const hashes = new Uint32Array(FRAME_HEIGHT);
  const flatRows = new Uint8Array(FRAME_HEIGHT);
  for (let y = 0; y < FRAME_HEIGHT; y++) {
    const start = y * ROW_STRIDE;
    const r0 = pixels[start];
    const g0 = pixels[start + 1];
    const b0 = pixels[start + 2];
    let flat = 1;
    let hash = 0x811c9dc5;
    for (let x = 0; x < FRAME_WIDTH; x++) {
      const p = start + x * 4;
      const r = pixels[p];
      const g = pixels[p + 1];
      const b = pixels[p + 2];
      if (r !== r0 || g !== g0 || b !== b0) flat = 0;
      hash ^= r;
      hash = Math.imul(hash, 0x01000193);
      hash ^= g;
      hash = Math.imul(hash, 0x01000193);
      hash ^= b;
      hash = Math.imul(hash, 0x01000193);
    }
    hashes[y] = hash >>> 0;
    flatRows[y] = flat;
  }
  return { hashes, flatRows };
}

function runScrollStitchHashes() {
  const frameStats = syntheticFrames.map(hashFrameRows);
  let matchedRows = 0;
  for (let i = 1; i < frameStats.length; i++) {
    const prev = frameStats[i - 1];
    const curr = frameStats[i];
    const prevLookup = new Map();
    for (let y = HEADER_ROWS; y < FRAME_HEIGHT; y++) {
      if (!prev.flatRows[y]) prevLookup.set(prev.hashes[y], y);
    }
    for (let y = HEADER_ROWS; y < FRAME_HEIGHT; y++) {
      if (!curr.flatRows[y] && prevLookup.has(curr.hashes[y])) matchedRows++;
    }
  }
  return matchedRows;
}

// 4. 60 seconds (1,800 ticks at 30 fps) of motion viewport calculations.
const TOTAL_TICKS = 60 * 30;
const TICK_MS = 1000 / 30;
const syntheticClicks = [
  { ms: 4_000, x: 0.22, y: 0.28 },
  { ms: 6_200, x: 0.28, y: 0.34 },
  { ms: 15_000, x: 0.88, y: 0.16 },
  { ms: 29_500, x: 0.14, y: 0.84 },
  { ms: 41_000, x: 0.52, y: 0.48 },
  { ms: 51_500, x: 0.78, y: 0.72 },
];

function clamp(value, lo, hi) {
  return value < lo ? lo : value > hi ? hi : value;
}

function easeInOut(t) {
  const c = clamp(t, 0, 1);
  return c * c * (3 - 2 * c);
}

function runMotionViewportTicks() {
  // Cluster nearby clicks into zoom windows.
  const zooms = [];
  for (const click of syntheticClicks) {
    const prev = zooms[zooms.length - 1];
    const startMs = Math.max(0, click.ms - 500);
    const endMs = Math.min(60_000, click.ms + 2_200);
    if (prev && startMs <= prev.endMs + 400) {
      prev.endMs = Math.max(prev.endMs, endMs);
      prev.targetX = (prev.targetX + click.x) / 2;
      prev.targetY = (prev.targetY + click.y) / 2;
    } else {
      zooms.push({ startMs, endMs, targetX: click.x, targetY: click.y, scale: 1.75 });
    }
  }

  let pointerX = 0.5;
  let pointerY = 0.5;
  let checksum = 0;

  for (let tick = 0; tick < TOTAL_TICKS; tick++) {
    const ms = tick * TICK_MS;
    const rawX = 0.5 + 0.38 * Math.sin(tick * 0.017);
    const rawY = 0.5 + 0.34 * Math.cos(tick * 0.013);
    pointerX += (rawX - pointerX) * 0.22;
    pointerY += (rawY - pointerY) * 0.22;

    let scale = 1;
    let focusX = 0.5;
    let focusY = 0.5;
    for (const z of zooms) {
      if (ms < z.startMs || ms > z.endMs) continue;
      const enter = easeInOut((ms - z.startMs) / 450);
      const exit = easeInOut((z.endMs - ms) / 450);
      const weight = Math.min(enter, exit);
      scale = 1 + (z.scale - 1) * weight;
      focusX = 0.5 + (z.targetX - 0.5) * weight;
      focusY = 0.5 + (z.targetY - 0.5) * weight;
      break;
    }

    const halfW = 0.5 / scale;
    const halfH = 0.5 / scale;
    const viewX = clamp(focusX, halfW, 1 - halfW) - halfW;
    const viewY = clamp(focusY, halfH, 1 - halfH) - halfH;
    const camX = pointerX > 0.55 ? 0.04 : 0.78;
    const camY = pointerY > 0.65 ? 0.06 : 0.76;
    checksum += viewX + viewY + scale + camX + camY;
  }
  return checksum;
}

// 5. Idle timing check (5 x 100 ms pauses).
async function runIdleCheck() {
  const intervalMs = 100;
  const rounds = 5;
  const jitters = [];
  const wallStart = performance.now();
  const cpuStart = process.cpuUsage();

  for (let i = 0; i < rounds; i++) {
    const t0 = performance.now();
    await new Promise((resolve) => setTimeout(resolve, intervalMs));
    jitters.push(performance.now() - t0 - intervalMs);
  }

  const cpuDelta = process.cpuUsage(cpuStart);
  const wallMs = performance.now() - wallStart;
  const cpuMs = (cpuDelta.user + cpuDelta.system) / 1000;
  const cpuPct = wallMs > 0 ? (cpuMs / wallMs) * 100 : 0;
  return { wallMs, cpuMs, cpuPct, jitter: summarize(jitters) };
}

async function main() {
  const takeResult = bench(2, 15, runTakeIndexAndFilter);
  const canvasResult = bench(3, 25, runPreviewCanvasMetadata);
  const stitchResult = bench(1, 5, runScrollStitchHashes);
  const motionResult = bench(3, 25, runMotionViewportTicks);
  const idleResult = await runIdleCheck();

  console.log('Capture & Record synthetic measurements');
  console.log(`OS: ${platform()} ${release()} (${arch()})`);
  console.log(`CPU: ${cpuList.length} x ${cpuModel}`);
  console.log(`RAM: ${ramGiB} GiB`);
  console.log(`Node: ${process.version}\n`);

  const rows = [
    [
      'Index & filter 1,000 synthetic takes',
      fmtMs(takeResult.median),
      `${fmtMs(takeResult.min)} – ${fmtMs(takeResult.max)}`,
      fmtMs(takeResult.spread),
      `${takeResult.last.matched} matched, ${takeResult.last.favourites} fav`,
    ],
    [
      '4K preview canvas metadata (1x, 1.5x, 2x)',
      fmtMs(canvasResult.median),
      `${fmtMs(canvasResult.min)} – ${fmtMs(canvasResult.max)}`,
      fmtMs(canvasResult.spread),
      `${canvasResult.last} tile entries`,
    ],
    [
      'Scroll-stitch row hashes (20 x 600x500 RGBA)',
      fmtMs(stitchResult.median),
      `${fmtMs(stitchResult.min)} – ${fmtMs(stitchResult.max)}`,
      fmtMs(stitchResult.spread),
      `${stitchResult.last} non-flat row hits`,
    ],
    [
      'Motion viewport (60 s / 1,800 ticks @ 30 fps)',
      fmtMs(motionResult.median),
      `${fmtMs(motionResult.min)} – ${fmtMs(motionResult.max)}`,
      fmtMs(motionResult.spread),
      '6 clicks clustered',
    ],
    [
      'Idle timer wake drift (5 x 100 ms)',
      fmtMs(idleResult.jitter.median),
      `${fmtMs(idleResult.jitter.min)} – ${fmtMs(idleResult.jitter.max)}`,
      fmtMs(idleResult.jitter.spread),
      `CPU ${idleResult.cpuMs.toFixed(2)} ms / ${idleResult.wallMs.toFixed(0)} ms (${idleResult.cpuPct.toFixed(2)}%)`,
    ],
  ];

  console.log('| Workload | Median | Min – Max | Spread | Detail |');
  console.log('| --- | --- | --- | --- | --- |');
  for (const row of rows) console.log(`| ${row.join(' | ')} |`);

  console.log(
    '\nNote: These synthetic measurements run pure JavaScript in Node on generated data. They do not measure real GPU encoding, native screen capture APIs, disk I/O, window compositing, or live OS capture permissions.',
  );
}

main().catch((err) => {
  console.error(err);
  process.exitCode = 1;
});
