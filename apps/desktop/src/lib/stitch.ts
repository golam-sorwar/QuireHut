/**
 * Guided scrolling-screenshot stitcher.
 * Detects fixed/sticky headers, vertical scroll overlap and repeated rows on RGBA frames,
 * keeping memory bounded and recommending split export for very tall pages.
 */

export interface Frame {
  width: number;
  height: number;
  data: Uint8ClampedArray;
}

export interface StitchSeam {
  /** Y coordinate in the stitched image where the new frame begins. */
  y: number;
  /** Number of overlapping rows matched against the previous frame. */
  overlap: number;
  /** Height of a detected sticky header skipped from the appended frame. */
  stickyHeader: number;
  /** Match confidence in [0, 1]. Higher is better. */
  confidence: number;
  /** Set when another non-adjacent overlap fits almost as well, or no match was certain. */
  ambiguous: boolean;
}

export interface StitchResult {
  width: number;
  height: number;
  data: Uint8ClampedArray;
  seams: StitchSeam[];
  skippedDuplicates: number;
  /** Set when the stitched height hit the memory cap and remaining frames were split/omitted. */
  truncated: boolean;
}

export const MAX_STITCH_HEIGHT = 16_384;

/** Mean absolute RGB difference per sampled pixel between row `y1` of `a` and row `y2` of `b`. */
function rowDiff(a: Frame, y1: number, b: Frame, y2: number): number {
  const w = Math.min(a.width, b.width);
  const step = Math.max(1, Math.floor(w / 96));
  const off1 = y1 * a.width * 4;
  const off2 = y2 * b.width * 4;
  let sum = 0;
  let count = 0;
  for (let x = 0; x < w; x += step) {
    const i1 = off1 + x * 4;
    const i2 = off2 + x * 4;
    sum +=
      Math.abs(a.data[i1]! - b.data[i2]!) +
      Math.abs(a.data[i1 + 1]! - b.data[i2 + 1]!) +
      Math.abs(a.data[i1 + 2]! - b.data[i2 + 2]!);
    count += 3;
  }
  return count ? sum / count : 255;
}

/** Counts identical top rows shared by two consecutive frames (e.g. a sticky navigation bar). */
export function detectStickyHeader(prev: Frame, next: Frame): number {
  const maxHeader = Math.min(Math.floor(Math.min(prev.height, next.height) * 0.35), 240);
  let h = 0;
  while (h < maxHeader && rowDiff(prev, h, next, h) < 2.5) {
    h++;
  }
  // Ignore tiny 1–3 px borders and content identical all the way down.
  return h >= 4 && h < maxHeader ? h : 0;
}

/** Mean absolute RGB difference per sampled pixel between row `y1` of `a` and row `y2` of `b`. */
function pairDiff(a: Frame, y1: number, b: Frame, y2: number, cols: number[]): { diff: number; informative: boolean } | null {
  const off1 = y1 * a.width * 4;
  const off2 = y2 * b.width * 4;
  let sum = 0;
  let count = 0;
  let c1: [number, number, number] | null = null;
  let c2: [number, number, number] | null = null;
  let vary1 = false;
  let vary2 = false;
  for (const x of cols) {
    const i1 = off1 + x * 4;
    const i2 = off2 + x * 4;
    const r1 = a.data[i1]!;
    const g1 = a.data[i1 + 1]!;
    const b1 = a.data[i1 + 2]!;
    const r2 = b.data[i2]!;
    const g2 = b.data[i2 + 1]!;
    const b2 = b.data[i2 + 2]!;
    if (!c1) c1 = [r1, g1, b1];
    else if (!vary1 && (Math.abs(r1 - c1[0]) > 2 || Math.abs(g1 - c1[1]) > 2 || Math.abs(b1 - c1[2]) > 2)) vary1 = true;
    if (!c2) c2 = [r2, g2, b2];
    else if (!vary2 && (Math.abs(r2 - c2[0]) > 2 || Math.abs(g2 - c2[1]) > 2 || Math.abs(b2 - c2[2]) > 2)) vary2 = true;
    sum += Math.abs(r1 - r2) + Math.abs(g1 - g2) + Math.abs(b1 - b2);
    count += 3;
  }
  if (!count || !c1 || !c2) return null;
  if (!vary1 && !vary2) {
    const same = Math.abs(c1[0] - c2[0]) <= 2 && Math.abs(c1[1] - c2[1]) <= 2 && Math.abs(c1[2] - c2[2]) <= 2;
    if (same && (flatRun(a, y1, cols, c1) || flatRun(b, y2, cols, c2))) return null;
  }
  return { diff: sum / count, informative: true };
}

/** True when a one-colour row is part of a flat run, such as a blank gap. */
function flatRun(frame: Frame, y: number, cols: number[], rgb: [number, number, number]): boolean {
  for (const ny of [y - 1, y + 1]) {
    if (ny < 0 || ny >= frame.height) continue;
    const off = ny * frame.width * 4;
    let same = true;
    for (const x of cols) {
      const i = off + x * 4;
      if (
        Math.abs(frame.data[i]! - rgb[0]) > 2 ||
        Math.abs(frame.data[i + 1]! - rgb[1]) > 2 ||
        Math.abs(frame.data[i + 2]! - rgb[2]) > 2
      ) {
        same = false;
        break;
      }
    }
    if (same) return true;
  }
  return false;
}

function allCols(width: number): number[] {
  const cols: number[] = [];
  const step = Math.max(1, Math.floor(width / 96));
  for (let x = 0; x < width; x += step) cols.push(x);
  return cols;
}

function fixedColumns(prev: Frame, next: Frame, stickyHeader: number): number[] {
  const width = Math.min(prev.width, next.width);
  const top = Math.max(0, stickyHeader);
  const bottom = Math.min(prev.height, next.height);
  if (width < 1 || bottom - top < 4) return [];
  const rows: number[] = [];
  const step = Math.max(1, Math.floor((bottom - top) / 64));
  for (let y = top; y < bottom; y += step) rows.push(y);
  const cols: number[] = [];
  const colStep = Math.max(1, Math.floor(width / 96));
  for (let x = 0; x < width; x += colStep) {
    let same = 0;
    for (const y of rows) {
      const i1 = (y * prev.width + x) * 4;
      const i2 = (y * next.width + x) * 4;
      if (
        Math.abs(prev.data[i1]! - next.data[i2]!) <= 2 &&
        Math.abs(prev.data[i1 + 1]! - next.data[i2 + 1]!) <= 2 &&
        Math.abs(prev.data[i1 + 2]! - next.data[i2 + 2]!) <= 2
      )
        same++;
    }
    if (same / rows.length >= 0.95) continue;
    cols.push(x);
  }
  return cols;
}

/**
 * Finds the best vertical overlap between the bottom of `prev` and the scrollable body of `next`
 * (starting at `stickyHeader`). Returns `{ overlap, confidence, duplicate, ambiguous }`.
 */
export function findVerticalOverlap(
  prev: Frame,
  next: Frame,
  stickyHeader: number,
): { overlap: number; confidence: number; duplicate: boolean; ambiguous: boolean } {
  const bodyH = next.height - stickyHeader;
  if (bodyH < 8 || prev.height < 8) {
    return { overlap: 0, confidence: 0, duplicate: false, ambiguous: true };
  }

  // Check if the frame did not scroll at all (entire scrollable body is identical).
  let sameRows = 0;
  let informedRows = 0;
  const checkStep = Math.max(1, Math.floor(bodyH / 24));
  const dupCols = allCols(Math.min(prev.width, next.width));
  for (let r = stickyHeader; r < Math.min(prev.height, next.height); r += checkStep) {
    const pair = pairDiff(prev, r, next, r, dupCols);
    if (!pair) continue;
    informedRows++;
    if (pair.diff < 2.5) sameRows++;
  }
  const looksDuplicate = informedRows >= 3 && sameRows / informedRows > 0.95;

  const maxOverlap = Math.min(prev.height - stickyHeader, bodyH - 4);
  const minOverlap = Math.min(12, maxOverlap);
  if (maxOverlap < minOverlap || minOverlap < 1) {
    return { overlap: 0, confidence: 0, duplicate: false, ambiguous: true };
  }

  const cols = looksDuplicate ? dupCols : fixedColumns(prev, next, stickyHeader);
  const candidates: { overlap: number; mean: number }[] = [];
  const score = (overlap: number) => {
    const startPrev = prev.height - overlap;
    const sampleCount = Math.min(overlap, 20);
    const step = Math.max(1, Math.floor(overlap / sampleCount));
    let err = 0;
    let n = 0;
    for (let k = 0; k < overlap; k += step) {
      const pair = pairDiff(prev, startPrev + k, next, stickyHeader + k, cols);
      if (!pair) continue;
      err += pair.diff;
      n++;
    }
    if (n) candidates.push({ overlap, mean: err / n });
  };
  if (prev.height - stickyHeader >= bodyH) score(bodyH);
  for (let overlap = maxOverlap; overlap >= minOverlap; overlap--) {
    if (overlap === bodyH) continue;
    score(overlap);
  }

  if (!candidates.length) {
    return { overlap: 0, confidence: 0, duplicate: false, ambiguous: true };
  }

  let best = candidates[0]!;
  for (const c of candidates) {
    if (c.mean < best.mean || (c.mean === best.mean && c.overlap > best.overlap)) best = c;
  }
  let second: { overlap: number; mean: number } | null = null;
  for (const c of candidates) {
    if (Math.abs(c.overlap - best.overlap) <= 2) continue;
    if (!second || c.mean < second.mean) second = c;
  }

  const ambiguous = second !== null && second.mean <= best.mean + 2 && second.mean <= 16;
  if (looksDuplicate && best.overlap === bodyH && best.mean < 2.5 && !ambiguous) {
    return { overlap: bodyH, confidence: 1, duplicate: true, ambiguous: false };
  }
  const confidence = Math.max(0, Math.min(1, 1 - best.mean / 48));
  if (best.mean > 16) {
    return { overlap: 0, confidence: 0, duplicate: false, ambiguous: true };
  }
  if (ambiguous) {
    return { overlap: best.overlap, confidence: Math.min(confidence, 0.3), duplicate: false, ambiguous: true };
  }
  return { overlap: best.overlap, confidence, duplicate: false, ambiguous: false };
}

/** Stitches an ordered list of scrolling frames into one bounded RGBA image. */
export function stitchFrames(frames: Frame[], maxHeight = MAX_STITCH_HEIGHT): StitchResult {
  if (!frames.length) {
    return { width: 0, height: 0, data: new Uint8ClampedArray(0), seams: [], skippedDuplicates: 0, truncated: false };
  }
  const first = frames[0]!;
  const width = first.width;
  const strips: { frame: Frame; fromY: number; rows: number }[] = [
    { frame: first, fromY: 0, rows: Math.min(first.height, maxHeight) },
  ];
  let totalHeight = strips[0]!.rows;
  const seams: StitchSeam[] = [];
  let skippedDuplicates = 0;
  let truncated = first.height > maxHeight;
  let prev = first;

  for (let i = 1; i < frames.length; i++) {
    const next = frames[i]!;
    if (next.width !== width) continue;
    const sticky = detectStickyHeader(prev, next);
    const match = findVerticalOverlap(prev, next, sticky);
    if (match.duplicate) {
      skippedDuplicates++;
      continue;
    }
    const startY = sticky + match.overlap;
    const newRows = next.height - startY;
    if (newRows <= 0) {
      skippedDuplicates++;
      continue;
    }
    if (totalHeight + newRows > maxHeight) {
      const fit = Math.max(0, maxHeight - totalHeight);
      if (fit > 0) {
        seams.push({
          y: totalHeight,
          overlap: match.overlap,
          stickyHeader: sticky,
          confidence: match.confidence,
          ambiguous: match.ambiguous,
        });
        strips.push({ frame: next, fromY: startY, rows: fit });
        totalHeight += fit;
      }
      truncated = true;
      break;
    }
    seams.push({
      y: totalHeight,
      overlap: match.overlap,
      stickyHeader: sticky,
      confidence: match.confidence,
      ambiguous: match.ambiguous,
    });
    strips.push({ frame: next, fromY: startY, rows: newRows });
    totalHeight += newRows;
    prev = next;
  }

  const out = new Uint8ClampedArray(width * totalHeight * 4);
  let dstRow = 0;
  for (const s of strips) {
    const srcStart = s.fromY * width * 4;
    const srcEnd = (s.fromY + s.rows) * width * 4;
    out.set(s.frame.data.subarray(srcStart, srcEnd), dstRow * width * 4);
    dstRow += s.rows;
  }

  return { width, height: totalHeight, data: out, seams, skippedDuplicates, truncated };
}

/**
 * Splits a tall scrolling capture into ordered, bounded parts (each <= `maxPartHeight`)
 * without dropping or duplicating any rows across part boundaries.
 */
export function stitchFramesSplit(frames: Frame[], maxPartHeight = MAX_STITCH_HEIGHT): StitchResult[] {
  if (!frames.length) return [];
  const first = frames[0]!;
  const width = first.width;
  const strips: { frame: Frame; fromY: number; rows: number; seam?: StitchSeam }[] = [
    { frame: first, fromY: 0, rows: first.height },
  ];
  let skippedDuplicates = 0;
  let prev = first;
  for (let i = 1; i < frames.length; i++) {
    const next = frames[i]!;
    if (next.width !== width) continue;
    const sticky = detectStickyHeader(prev, next);
    const match = findVerticalOverlap(prev, next, sticky);
    if (match.duplicate) {
      skippedDuplicates++;
      continue;
    }
    const startY = sticky + match.overlap;
    const newRows = next.height - startY;
    if (newRows <= 0) {
      skippedDuplicates++;
      continue;
    }
    strips.push({
      frame: next,
      fromY: startY,
      rows: newRows,
      seam: { y: 0, overlap: match.overlap, stickyHeader: sticky, confidence: match.confidence, ambiguous: match.ambiguous },
    });
    prev = next;
  }

  // Partition strips into contiguous parts <= maxPartHeight, splitting individual strips if needed.
  const parts: StitchResult[] = [];
  let curStrips: { frame: Frame; fromY: number; rows: number }[] = [];
  let curSeams: StitchSeam[] = [];
  let curH = 0;

  const flush = () => {
    if (!curH) return;
    const out = new Uint8ClampedArray(width * curH * 4);
    let dstRow = 0;
    for (const s of curStrips) {
      out.set(s.frame.data.subarray(s.fromY * width * 4, (s.fromY + s.rows) * width * 4), dstRow * width * 4);
      dstRow += s.rows;
    }
    parts.push({ width, height: curH, data: out, seams: curSeams, skippedDuplicates, truncated: false });
    curStrips = [];
    curSeams = [];
    curH = 0;
  };

  for (const strip of strips) {
    let offset = strip.fromY;
    let remaining = strip.rows;
    let seamPending = strip.seam;
    while (remaining > 0) {
      const room = maxPartHeight - curH;
      if (room <= 0) {
        flush();
        continue;
      }
      const take = Math.min(remaining, room);
      if (seamPending && curH > 0) {
        curSeams.push({ ...seamPending, y: curH });
        seamPending = undefined;
      }
      curStrips.push({ frame: strip.frame, fromY: offset, rows: take });
      curH += take;
      offset += take;
      remaining -= take;
      if (curH >= maxPartHeight) flush();
    }
  }
  flush();
  return parts;
}

/** One scrolling capture. Only the last two frames and the current tile are kept. */
export interface StitchStream {
  add(frame: Frame): void;
  undo(): boolean;
  preview(): StitchResult;
  takeNext(): StitchResult | null;
  count(): number;
  release(): void;
  /** Frames whose pixels are still held. Never more than two. */
  retainedFrames(): number;
}

export function createStitchStream(maxHeight = MAX_STITCH_HEIGHT): StitchStream {
  let width = 0;
  let height = 0;
  let tile: Uint8ClampedArray | null = null;
  let prev: Frame | null = null;
  let older: Frame | null = null;
  let seams: StitchSeam[] = [];
  let skipped = 0;
  let added = 0;
  let truncated = false;
  const sealed: StitchResult[] = [];
  let snap: {
    height: number;
    seams: StitchSeam[];
    skipped: number;
    added: number;
    prev: Frame | null;
    older: Frame | null;
    sealed: number;
    truncated: boolean;
    tile: Uint8ClampedArray | null;
  } | null = null;

  const copyFrame = (frame: Frame): Frame => ({
    width: frame.width,
    height: frame.height,
    data: new Uint8ClampedArray(frame.data),
  });

  const ensure = (rows: number) => {
    const need = width * rows * 4;
    if (!tile || tile.length < need) {
      const next = new Uint8ClampedArray(Math.max(need, width * Math.max(rows, 1) * 4));
      if (tile && height) next.set(tile.subarray(0, width * height * 4));
      tile = next;
    }
  };

  const picture = (): StitchResult => {
    const data = new Uint8ClampedArray(width * height * 4);
    if (tile && height) data.set(tile.subarray(0, data.length));
    return { width, height, data, seams: seams.map((seam) => ({ ...seam })), skippedDuplicates: skipped, truncated };
  };

  return {
    retainedFrames: () => (prev ? 1 : 0) + (older ? 1 : 0),
    count: () => added,
    add(frame) {
      snap = {
        height,
        seams: seams.map((seam) => ({ ...seam })),
        skipped,
        added,
        prev,
        older,
        sealed: sealed.length,
        truncated,
        tile: tile && height ? tile.slice(0, width * height * 4) : null,
      };
      if (!prev) {
        width = frame.width;
        const rows = Math.min(frame.height, maxHeight);
        height = 0;
        ensure(rows);
        tile!.set(frame.data.subarray(0, width * rows * 4));
        height = rows;
        truncated = frame.height > maxHeight;
        prev = copyFrame(frame);
        older = null;
        added = 1;
        seams = [];
        return;
      }
      if (frame.width !== width) return;
      const sticky = detectStickyHeader(prev, frame);
      const match = findVerticalOverlap(prev, frame, sticky);
      const startY = sticky + (match.duplicate ? frame.height : match.overlap);
      const newRows = match.duplicate ? 0 : frame.height - startY;
      if (newRows <= 0) {
        skipped += 1;
      } else if (height + newRows > maxHeight) {
        if (height > 0) sealed.push(picture());
        const rows = Math.min(newRows, maxHeight);
        height = 0;
        seams = [];
        truncated = true;
        ensure(rows);
        const from = startY * width * 4;
        tile!.set(frame.data.subarray(from, from + rows * width * 4));
        height = rows;
      } else {
        ensure(height + newRows);
        const from = startY * width * 4;
        tile!.set(frame.data.subarray(from, from + newRows * width * 4), height * width * 4);
        seams.push({
          y: height,
          overlap: match.overlap,
          stickyHeader: sticky,
          confidence: match.confidence,
          ambiguous: match.ambiguous,
        });
        height += newRows;
      }
      older = prev;
      prev = copyFrame(frame);
      added += 1;
    },
    undo() {
      if (!snap) return false;
      height = snap.height;
      seams = snap.seams;
      skipped = snap.skipped;
      added = snap.added;
      prev = snap.prev;
      older = snap.older;
      truncated = snap.truncated;
      sealed.splice(snap.sealed);
      if (snap.tile && width) {
        ensure(snap.height);
        tile!.set(snap.tile);
      } else if (!snap.height) {
        tile = null;
      }
      snap = null;
      return true;
    },
    preview: () => picture(),
    takeNext() {
      if (sealed.length) return sealed.shift() ?? null;
      if (!height) return null;
      const part = picture();
      height = 0;
      seams = [];
      tile = null;
      return part;
    },
    release() {
      tile = null;
      prev = null;
      older = null;
      snap = null;
      sealed.splice(0);
      height = 0;
      added = 0;
      skipped = 0;
      truncated = false;
    },
  };
}
