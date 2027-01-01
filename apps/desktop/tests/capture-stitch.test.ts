import { describe, expect, it } from 'vitest';
import { findVerticalOverlap, stitchFrames, type Frame } from '@/lib/stitch';

const W = 600;
const H = 2600;
const VIEW = 500;

function hash(x: number, y: number, seed: number): number {
  let n = (x * 374761393 + y * 668265263 + seed * 69069) | 0;
  n = Math.imul(n ^ (n >>> 13), 1274126177);
  return (n ^ (n >>> 16)) >>> 0;
}

function blankPage(): Uint8ClampedArray {
  const data = new Uint8ClampedArray(W * H * 4);
  for (let i = 0; i < data.length; i += 4) {
    data[i] = 250;
    data[i + 1] = 249;
    data[i + 2] = 246;
    data[i + 3] = 255;
  }
  return data;
}

function rect(data: Uint8ClampedArray, x: number, y: number, w: number, h: number, r: number, g: number, b: number) {
  for (let py = y; py < y + h && py < H; py++) {
    if (py < 0) continue;
    for (let px = x; px < x + w && px < W; px++) {
      if (px < 0) continue;
      const i = (py * W + px) * 4;
      data[i] = r;
      data[i + 1] = g;
      data[i + 2] = b;
      data[i + 3] = 255;
    }
  }
}

function textBlock(data: Uint8ClampedArray, y: number, height: number, seed: number, x0 = 56, width = 488) {
  for (let y0 = 0; y0 < height; y0++) {
    const row = y + y0;
    if (row >= H) break;
    // Glyph-like dark and mid-tone strokes vary in both x and y.
    for (let x = x0; x < x0 + width; x++) {
      const cell = hash(Math.floor(x / 4), Math.floor(y0 / 2), seed);
      if (cell % 7 === 0) {
        const i = (row * W + x) * 4;
        data[i] = 24 + (cell % 40);
        data[i + 1] = 28 + (cell % 30);
        data[i + 2] = 42 + (cell % 50);
      } else if (cell % 11 === 0) {
        const i = (row * W + x) * 4;
        data[i] = 170 + (cell % 50);
        data[i + 1] = 120 + (cell % 40);
        data[i + 2] = 100;
      }
    }
  }
}

function paragraph(data: Uint8ClampedArray, y: number, lines: number, seed: number) {
  for (let l = 0; l < lines; l++) {
    const indent = (hash(l, y, seed) % 4) * 14;
    const width = 340 + (hash(l + 7, y, seed) % 150) - indent;
    textBlock(data, y + l * 18, 11, seed + l * 31 + y, 56 + indent, width);
  }
}

function sevenSegDigit(data: Uint8ClampedArray, x: number, y: number, digit: number) {
  const segments: Record<number, string[]> = {
    0: ['111', '101', '101', '101', '111'],
    1: ['010', '110', '010', '010', '111'],
    2: ['111', '001', '111', '100', '111'],
    3: ['111', '001', '111', '001', '111'],
    4: ['101', '101', '111', '001', '001'],
    5: ['111', '100', '111', '001', '111'],
    6: ['111', '100', '111', '101', '111'],
    7: ['111', '001', '010', '010', '010'],
    8: ['111', '101', '111', '101', '111'],
    9: ['111', '101', '111', '001', '111'],
  };
  const glyph = segments[digit] ?? segments[0]!;
  for (let gy = 0; gy < glyph.length; gy++) {
    for (let gx = 0; gx < 3; gx++) {
      if (glyph[gy]![gx] === '1') rect(data, x + gx * 5, y + gy * 6, 5, 6, 22, 24, 32);
    }
  }
}

function numberAt(data: Uint8ClampedArray, x: number, y: number, value: number, digits = 4) {
  let v = value;
  for (let d = digits - 1; d >= 0; d--) {
    sevenSegDigit(data, x + d * 18, y, v % 10);
    v = Math.floor(v / 10);
  }
}

function makeTextPage(): Uint8ClampedArray {
  const page = blankPage();
  for (let y = 60; y < 2480; y += 145) {
    rect(page, 48, y - 14, 90 + (y % 70), 10, 92, 50 + (y % 80), 44);
    paragraph(page, y, 4 + (y % 3), y);
  }
  return page;
}

function makeHeaderPage(): Uint8ClampedArray {
  const page = makeTextPage();
  rect(page, 0, 0, W, 48, 32, 62, 118);
  for (let x = 20; x < W - 20; x += 42) {
    rect(page, x, 12, 24 + (x % 13), 22, 240, 240 - (x % 30), 220);
  }
  return page;
}

function makeTablePage(): Uint8ClampedArray {
  const page = blankPage();
  for (let row = 0; row * 44 + 44 <= H; row++) {
    const y = row * 44;
    rect(page, 40, y, 520, 2, 30, 30, 40);
    textBlock(page, y + 10, 16, row * 17 + 3, 60, 130 + (row % 5) * 12);
    numberAt(page, 280, y + 7, row * 37 + 1009, 4);
    textBlock(page, y + 10, 16, row * 29 + 11, 420, 118);
  }
  return page;
}

function makeRepeatedRowsPage(): Uint8ClampedArray {
  const page = blankPage();
  const block = 40;
  for (let row = 0; row * block < H; row++) {
    const y = row * block;
    rect(page, 0, y, W, 2, 60, 74, 96);
    textBlock(page, y + 7, 18, 777, 50, 180);
    rect(page, 250, y + 8, 68, 20, 70, 100, 160);
    textBlock(page, y + 7, 18, 888, 340, 210);
  }
  return page;
}

function makeBlankGapsPage(): Uint8ClampedArray {
  const page = blankPage();
  paragraph(page, 80, 6, 11);
  textBlock(page, 260, 20, 12);
  textBlock(page, 360, 20, 13);
  textBlock(page, 540, 24, 14);
  // Rows 700..1940 are one blank colour.
  paragraph(page, 2010, 6, 21);
  textBlock(page, 2220, 22, 22);
  textBlock(page, 2380, 22, 23);
  return page;
}

function makeSidebarPage(): Uint8ClampedArray {
  const page = blankPage();
  for (let y = 40; y < 2500; y += 120) {
    rect(page, 90, y, 70 + (y % 80), 12, 70, 110 + (y % 70), 84);
    paragraph(page, y + 20, 4, y + 5);
  }
  // Page body has no pixels in the sidebar columns.
  return page;
}

function makeMovingPage(): Uint8ClampedArray {
  const page = makeTextPage();
  // A picture area that changes for every captured frame.
  rect(page, 390, 860, 150, 300, 30, 80, 150);
  for (let i = 0; i < 6; i++) {
    rect(page, 410 + i * 18, 900 + i * 36, 26, 30, 220, 90 + i * 20, 40);
  }
  return page;
}

function makeSidebarOverlay(): Uint8ClampedArray {
  const data = new Uint8ClampedArray(72 * VIEW * 4);
  for (let i = 0; i < data.length; i += 4) {
    data[i] = 38;
    data[i + 1] = 48;
    data[i + 2] = 66;
    data[i + 3] = 255;
  }
  for (let y = 28; y < VIEW; y += 76) {
    const icon = hash(7, y, 91) % 4;
    rect(data, 14, y, 44, 44, 210, 220 - icon * 20, 200);
    for (let k = 0; k < 6; k++) {
      const x = 14 + ((hash(k, y, 3) % 36) + 4);
      const yy = y + ((hash(k, y, 5) % 36) + 4);
      if (yy < VIEW - 6) {
        const i = (yy * 72 + x) * 4;
        data[i] = 30;
        data[i + 1] = 40;
        data[i + 2] = 70;
      }
    }
  }
  return data;
}

function rawFrame(page: Uint8ClampedArray, offset: number, height = VIEW): Frame {
  const data = new Uint8ClampedArray(W * height * 4);
  data.set(page.subarray(offset * W * 4, (offset + height) * W * 4));
  return { width: W, height, data };
}

const OFFSETS = [0, 300, 600, 900, 1200, 1500, 1800, 2100];
const UNEVEN = [0, 173, 331, 612, 800, 1090, 1295, 1600, 1830, 2100];
const SMALL = [0, 480, 960, 1440, 1920, 2100];

function headerFrames(page: Uint8ClampedArray, offsets: number[]): Frame[] {
  const header = 48;
  const bodyH = VIEW - header;
  return offsets.map((offset) => {
    const data = new Uint8ClampedArray(W * VIEW * 4);
    data.set(page.subarray(0, header * W * 4), 0);
    const start = (header + offset) * W * 4;
    data.set(page.subarray(start, start + bodyH * W * 4), header * W * 4);
    return { width: W, height: VIEW, data };
  });
}

function sidebarFrames(page: Uint8ClampedArray, offsets: number[], overlay: Uint8ClampedArray): Frame[] {
  return offsets.map((offset) => {
    const frame = rawFrame(page, offset);
    for (let y = 0; y < VIEW; y++) {
      const src = y * 72 * 4;
      const dst = y * W * 4;
      frame.data.set(overlay.subarray(src, src + 72 * 4), dst);
    }
    return frame;
  });
}

function movingFrames(page: Uint8ClampedArray, offsets: number[]): Frame[] {
  // Redraw the moving picture for each frame so its pixels differ in every capture.
  return offsets.map((offset, index) => {
    const copy = new Uint8ClampedArray(page);
    const boxTop = 860;
    const boxH = 300;
    for (let y = boxTop; y < boxTop + boxH; y++) {
      for (let x = 390; x < 540; x++) {
        const i = (y * W + x) * 4;
        const v = hash(x + index * 13, y + index * 29, 400 + index);
        copy[i] = 40 + (v % 180);
        copy[i + 1] = 50 + ((v >>> 8) % 160);
        copy[i + 2] = 60 + ((v >>> 16) % 140);
        copy[i + 3] = 255;
      }
    }
    return rawFrame(copy, offset);
  });
}

type Compare = (result: { width: number; height: number; data: Uint8ClampedArray }) => void;

function exactPage(page: Uint8ClampedArray, x0 = 0, x1 = W): Compare {
  return (result) => {
    expect(result.width).toBe(W);
    expect(result.height).toBe(H);
    for (let y = 0; y < H; y++) {
      for (let x = x0; x < x1; x++) {
        const src = (y * W + x) * 4;
        const dst = src;
        if (
          result.data[dst] !== page[src] ||
          result.data[dst + 1] !== page[src + 1] ||
          result.data[dst + 2] !== page[src + 2] ||
          result.data[dst + 3] !== page[src + 3]
        ) {
          throw new Error(`pixel mismatch at ${x},${y}`);
        }
      }
    }
  };
}

function pages() {
  const text = makeTextPage();
  const header = makeHeaderPage();
  const table = makeTablePage();
  const repeated = makeRepeatedRowsPage();
  const gaps = makeBlankGapsPage();
  const sidebar = makeSidebarPage();
  const moving = makeMovingPage();
  return {
    text: { page: text, frames: OFFSETS.map((o) => rawFrame(text, o)), compare: exactPage(text), hard: false },
    uneven: { page: text, frames: UNEVEN.map((o) => rawFrame(text, o)), compare: exactPage(text), hard: false },
    header: { page: header, frames: headerFrames(header, OFFSETS), compare: exactPage(header), hard: false },
    table: { page: table, frames: OFFSETS.map((o) => rawFrame(table, o)), compare: exactPage(table), hard: false },
    repeated: {
      page: repeated,
      frames: OFFSETS.map((o) => rawFrame(repeated, o)),
      compare: exactPage(repeated),
      hard: true,
    },
    gaps: {
      page: gaps,
      frames: OFFSETS.map((o) => rawFrame(gaps, o)),
      compare: exactPage(gaps),
      hard: true,
    },
    sidebar: {
      page: sidebar,
      frames: sidebarFrames(sidebar, OFFSETS, makeSidebarOverlay()),
      compare: exactPage(sidebar, 80, W),
      hard: false,
    },
    moving: {
      page: moving,
      frames: movingFrames(moving, OFFSETS),
      compare: exactPage(moving),
      hard: true,
    },
    small: { page: table, frames: SMALL.map((o) => rawFrame(table, o)), compare: exactPage(table), hard: false },
  };
}

describe('scrolling capture never loses rows in silence', () => {
  it('joins each page exactly or marks the uncertain part', () => {
    const all = pages();
    for (const [name, item] of Object.entries(all)) {
      const result = stitchFrames(item.frames);
      const flagged = result.seams.some((seam) => seam.ambiguous);
      for (const seam of result.seams) {
        if (seam.ambiguous) expect(seam.confidence, name).toBeLessThanOrEqual(0.3);
      }
      if (item.hard) {
        if (!flagged) item.compare(result);
      } else {
        expect(flagged, `${name} should not be ambiguous`).toBe(false);
        item.compare(result);
      }
      if (name === 'repeated') expect(flagged, name).toBe(true);
      if (name === 'gaps') expect(flagged, name).toBe(true);
    }
  });

  it('marks an overlap ambiguous when a second place fits almost as well', () => {
    const page = makeRepeatedRowsPage();
    const prev = rawFrame(page, 0);
    const next = rawFrame(page, 300);
    const match = findVerticalOverlap(prev, next, 0);
    expect(match.ambiguous).toBe(true);
    expect(match.confidence).toBeLessThanOrEqual(0.3);
  });

  it('does not treat a blank gap as proof of an overlap', () => {
    const page = makeBlankGapsPage();
    const prev = rawFrame(page, 800);
    const next = rawFrame(page, 1000);
    const match = findVerticalOverlap(prev, next, 0);
    expect(match.ambiguous).toBe(true);
    expect(match.confidence).toBeLessThanOrEqual(0.3);
  });
});
