export type PointerSample = {
  tMs: number;
  x: number;
  y: number;
  click?: boolean;
};

export type ZoomWindow = {
  startMs: number;
  endMs: number;
  cx: number;
  cy: number;
  scale: number;
};

export type Viewport = {
  cx: number;
  cy: number;
  scale: number;
  left: number;
  top: number;
  width: number;
  height: number;
};

export type CameraSlot = {
  x: number;
  y: number;
  w: number;
  h: number;
};

export type AutoZoomOptions = {
  scale?: number;
  leadInMs?: number;
  holdMs?: number;
  mergeGapMs?: number;
  restRadius?: number;
  restMinMs?: number;
};

export const DEFAULT_AUTO_ZOOM_OPTIONS: Required<AutoZoomOptions> = {
  scale: 2.0,
  leadInMs: 300,
  holdMs: 1200,
  mergeGapMs: 600,
  restRadius: 0.04,
  restMinMs: 700,
};

export const DEFAULT_RAMP_MS = 350;
export const DEFAULT_SMOOTHING = 0.25;
export const DEFAULT_CAMERA_MARGIN = 0.04;

const GROUP_FIT_PADDING = 0.05;
const TIME_EPSILON_MS = 1e-9;

function finiteOr(value: number, fallback: number): number {
  return Number.isFinite(value) ? value : fallback;
}

function clamp(value: number, min: number, max: number): number {
  if (Number.isNaN(value)) return min;
  if (value < min) return min;
  if (value > max) return max;
  return value;
}

function sortSamples(samples: readonly PointerSample[], durationMs?: number): PointerSample[] {
  const indexed: Array<{ index: number; sample: PointerSample }> = [];
  for (let i = 0; i < samples.length; i += 1) {
    const s = samples[i];
    if (!s || !Number.isFinite(s.tMs) || !Number.isFinite(s.x) || !Number.isFinite(s.y)) continue;
    if (durationMs !== undefined && (s.tMs < 0 || s.tMs > durationMs)) continue;
    indexed.push({
      index: i,
      sample: {
        tMs: s.tMs,
        x: clamp(s.x, 0, 1),
        y: clamp(s.y, 0, 1),
        click: s.click === true,
      },
    });
  }
  indexed.sort((a, b) => a.sample.tMs - b.sample.tMs || a.index - b.index);
  return indexed.map((entry) => entry.sample);
}

/** Smooth cubic ease from 0 to 1, clamped outside that range. */
export function easeInOutCubic(t: number): number {
  const x = clamp(t, 0, 1);
  if (x < 0.5) {
    return 4 * x * x * x;
  }
  const f = -2 * x + 2;
  return 1 - (f * f * f) / 2;
}

/** Normalises a viewport with scale >= 1 so it never extends past [0, 1] on either axis. */
export function clampViewport(cx: number, cy: number, scale: number): Viewport {
  const safeScale = Math.max(1, finiteOr(scale, 1));
  const width = clamp(1 / safeScale, 0, 1);
  const height = width;
  const halfW = width / 2;
  const halfH = height / 2;
  const clampedCx = clamp(finiteOr(cx, 0.5), halfW, 1 - halfW);
  const clampedCy = clamp(finiteOr(cy, 0.5), halfH, 1 - halfH);
  const left = clamp(clampedCx - halfW, 0, 1 - width);
  const top = clamp(clampedCy - halfH, 0, 1 - height);
  return {
    cx: left + halfW,
    cy: top + halfH,
    scale: safeScale,
    left,
    top,
    width,
    height,
  };
}

type RawWindow = {
  startMs: number;
  endMs: number;
  points: Array<{ x: number; y: number }>;
};

function restingWindows(
  sorted: readonly PointerSample[],
  durationMs: number,
  leadInMs: number,
  holdMs: number,
  restRadius: number,
  restMinMs: number,
): RawWindow[] {
  const windows: RawWindow[] = [];
  let startIdx = 0;
  while (startIdx < sorted.length) {
    const first = sorted[startIdx];
    if (!first) break;
    let endIdx = startIdx;
    let sumX = first.x;
    let sumY = first.y;
    let count = 1;
    while (endIdx + 1 < sorted.length) {
      const candidate = sorted[endIdx + 1];
      if (!candidate) break;
      if (Math.hypot(candidate.x - first.x, candidate.y - first.y) > restRadius) break;
      endIdx += 1;
      sumX += candidate.x;
      sumY += candidate.y;
      count += 1;
    }
    const last = sorted[endIdx];
    if (last && last.tMs - first.tMs >= restMinMs) {
      const startMs = clamp(first.tMs - leadInMs, 0, durationMs);
      const endMs = clamp(Math.max(first.tMs + holdMs, last.tMs), 0, durationMs);
      if (endMs > startMs) {
        windows.push({
          startMs,
          endMs,
          points: [{ x: sumX / count, y: sumY / count }],
        });
      }
    }
    startIdx = endIdx + 1;
  }
  return windows;
}

/** Builds non-overlapping zoom windows from clicks, or resting clusters when no clicks exist. */
export function autoZooms(samples: readonly PointerSample[], durationMs: number, options: AutoZoomOptions = {}): ZoomWindow[] {
  if (!Number.isFinite(durationMs) || durationMs <= 0 || samples.length === 0) {
    return [];
  }
  const scale = Math.max(1, finiteOr(options.scale ?? DEFAULT_AUTO_ZOOM_OPTIONS.scale, DEFAULT_AUTO_ZOOM_OPTIONS.scale));
  const leadInMs = Math.max(
    0,
    finiteOr(options.leadInMs ?? DEFAULT_AUTO_ZOOM_OPTIONS.leadInMs, DEFAULT_AUTO_ZOOM_OPTIONS.leadInMs),
  );
  const holdMs = Math.max(0, finiteOr(options.holdMs ?? DEFAULT_AUTO_ZOOM_OPTIONS.holdMs, DEFAULT_AUTO_ZOOM_OPTIONS.holdMs));
  const mergeGapMs = Math.max(
    0,
    finiteOr(options.mergeGapMs ?? DEFAULT_AUTO_ZOOM_OPTIONS.mergeGapMs, DEFAULT_AUTO_ZOOM_OPTIONS.mergeGapMs),
  );
  const restRadius = Math.max(
    0,
    finiteOr(options.restRadius ?? DEFAULT_AUTO_ZOOM_OPTIONS.restRadius, DEFAULT_AUTO_ZOOM_OPTIONS.restRadius),
  );
  const restMinMs = Math.max(
    0,
    finiteOr(options.restMinMs ?? DEFAULT_AUTO_ZOOM_OPTIONS.restMinMs, DEFAULT_AUTO_ZOOM_OPTIONS.restMinMs),
  );

  const sorted = sortSamples(samples, durationMs);
  if (sorted.length === 0) {
    return [];
  }

  const clicks = sorted.filter((sample) => sample.click);
  const raw: RawWindow[] =
    clicks.length > 0
      ? clicks
          .map((click) => ({
            startMs: clamp(click.tMs - leadInMs, 0, durationMs),
            endMs: clamp(click.tMs + holdMs, 0, durationMs),
            points: [{ x: click.x, y: click.y }],
          }))
          .filter((win) => win.endMs > win.startMs)
      : restingWindows(sorted, durationMs, leadInMs, holdMs, restRadius, restMinMs);

  if (raw.length === 0) {
    return [];
  }

  raw.sort((a, b) => a.startMs - b.startMs || a.endMs - b.endMs);

  const firstRaw = raw[0];
  if (!firstRaw) {
    return [];
  }
  const merged: RawWindow[] = [{ startMs: firstRaw.startMs, endMs: firstRaw.endMs, points: [...firstRaw.points] }];
  for (let i = 1; i < raw.length; i += 1) {
    const next = raw[i];
    const current = merged[merged.length - 1];
    if (!next || !current) continue;
    if (next.startMs - current.endMs <= mergeGapMs) {
      current.endMs = Math.max(current.endMs, next.endMs);
      current.points.push(...next.points);
    } else {
      merged.push({ startMs: next.startMs, endMs: next.endMs, points: [...next.points] });
    }
  }

  return merged.map((group) => {
    let minX = 1;
    let maxX = 0;
    let minY = 1;
    let maxY = 0;
    for (const point of group.points) {
      if (point.x < minX) minX = point.x;
      if (point.x > maxX) maxX = point.x;
      if (point.y < minY) minY = point.y;
      if (point.y > maxY) maxY = point.y;
    }
    const rawCx = (minX + maxX) / 2;
    const rawCy = (minY + maxY) / 2;
    let groupScale = scale;
    if (group.points.length > 1) {
      // Expand the merged view whenever grouped clicks are wider than the default zoom frame.
      const needed = Math.max(maxX - minX, maxY - minY) + 2 * GROUP_FIT_PADDING;
      if (needed > 0) {
        groupScale = Math.min(scale, Math.max(1, 1 / needed));
      }
    }
    const fitted = clampViewport(rawCx, rawCy, groupScale);
    return {
      startMs: group.startMs,
      endMs: group.endMs,
      cx: fitted.cx,
      cy: fitted.cy,
      scale: fitted.scale,
    };
  });
}

function windowWeight(timeMs: number, zoom: ZoomWindow, rampMs: number): number {
  const span = zoom.endMs - zoom.startMs;
  if (span <= 0 || timeMs <= zoom.startMs || timeMs >= zoom.endMs) {
    return 0;
  }
  const effectiveRamp = Math.min(Math.max(0, rampMs), span / 2);
  if (effectiveRamp <= 0) {
    return 1;
  }
  if (timeMs < zoom.startMs + effectiveRamp) {
    return easeInOutCubic((timeMs - zoom.startMs) / effectiveRamp);
  }
  if (timeMs > zoom.endMs - effectiveRamp) {
    return easeInOutCubic((zoom.endMs - timeMs) / effectiveRamp);
  }
  return 1;
}

/** Computes the active viewport at timeMs, easing edges over rampMs so target points stay inside. */
export function viewportAt(timeMs: number, zooms: readonly ZoomWindow[], rampMs: number = DEFAULT_RAMP_MS): Viewport {
  const t = finiteOr(timeMs, 0);
  const safeRamp = Math.max(0, finiteOr(rampMs, DEFAULT_RAMP_MS));
  let bestZoom: ZoomWindow | undefined;
  let bestWeight = 0;

  for (const zoom of zooms) {
    if (!Number.isFinite(zoom.startMs) || !Number.isFinite(zoom.endMs)) continue;
    const weight = windowWeight(t, zoom, safeRamp);
    if (weight > bestWeight) {
      bestWeight = weight;
      bestZoom = zoom;
    }
  }

  if (!bestZoom || bestWeight <= 0) {
    return clampViewport(0.5, 0.5, 1);
  }

  const target = clampViewport(bestZoom.cx, bestZoom.cy, bestZoom.scale);
  // Interpolate the viewport rectangle edges so every point inside the target remains inside while ramping.
  const left = bestWeight * target.left;
  const top = bestWeight * target.top;
  const width = 1 + bestWeight * (target.width - 1);
  const scale = width > 0 ? 1 / width : 1;
  return clampViewport(left + width / 2, top + width / 2, scale);
}

function smoothedAnchor(sorted: readonly PointerSample[], index: number, smoothing: number): { x: number; y: number } {
  const current = sorted[index];
  if (!current) {
    return { x: 0.5, y: 0.5 };
  }
  if (index === 0 || index === sorted.length - 1 || current.click || smoothing <= 0) {
    return { x: current.x, y: current.y };
  }
  const prev = sorted[index - 1];
  const next = sorted[index + 1];
  if (!prev || !next) {
    return { x: current.x, y: current.y };
  }
  const avgX = (prev.x + next.x) / 2;
  const avgY = (prev.y + next.y) / 2;
  return {
    x: current.x + smoothing * (avgX - current.x),
    y: current.y + smoothing * (avgY - current.y),
  };
}

/** Smoothly interpolates pointer motion while keeping every click point exact at its timestamp. */
export function smoothPointerAt(
  timeMs: number,
  samples: readonly PointerSample[],
  smoothing: number = DEFAULT_SMOOTHING,
): { x: number; y: number; click: boolean } {
  const sorted = sortSamples(samples);
  const first = sorted[0];
  const last = sorted[sorted.length - 1];
  if (!first || !last) {
    return { x: 0.5, y: 0.5, click: false };
  }

  const t = finiteOr(timeMs, first.tMs);
  const s = clamp(finiteOr(smoothing, DEFAULT_SMOOTHING), 0, 1);

  let exactMatch: PointerSample | undefined;
  for (const sample of sorted) {
    if (Math.abs(sample.tMs - t) <= TIME_EPSILON_MS) {
      if (sample.click) {
        return { x: sample.x, y: sample.y, click: true };
      }
      if (!exactMatch) {
        exactMatch = sample;
      }
    }
  }
  if (exactMatch) {
    const idx = sorted.indexOf(exactMatch);
    const point = smoothedAnchor(sorted, idx, s);
    return { x: point.x, y: point.y, click: false };
  }

  if (t <= first.tMs) {
    return { x: first.x, y: first.y, click: false };
  }
  if (t >= last.tMs) {
    return { x: last.x, y: last.y, click: false };
  }

  let leftIdx = 0;
  for (let i = 0; i < sorted.length - 1; i += 1) {
    const a = sorted[i];
    const b = sorted[i + 1];
    if (a && b && t >= a.tMs && t <= b.tMs) {
      leftIdx = i;
      break;
    }
  }

  const a = sorted[leftIdx];
  const b = sorted[leftIdx + 1];
  if (!a || !b) {
    return { x: last.x, y: last.y, click: false };
  }
  const dt = b.tMs - a.tMs;
  if (dt <= 0) {
    return { x: b.x, y: b.y, click: b.click === true };
  }

  const u = clamp((t - a.tMs) / dt, 0, 1);
  const k = (1 - s) * u + s * easeInOutCubic(u);
  const pa = smoothedAnchor(sorted, leftIdx, s);
  const pb = smoothedAnchor(sorted, leftIdx + 1, s);
  return {
    x: pa.x + (pb.x - pa.x) * k,
    y: pa.y + (pb.y - pa.y) * k,
    click: false,
  };
}

function pointInSlot(px: number, py: number, slot: CameraSlot): boolean {
  return px >= slot.x && px <= slot.x + slot.w && py >= slot.y && py <= slot.y + slot.h;
}

/** Places the camera in a corner that stays clear of the pointer, starting from bottom-right. */
export function cameraAwayFromPointer(
  pointerX: number,
  pointerY: number,
  camW: number,
  camH: number,
  margin: number = DEFAULT_CAMERA_MARGIN,
): CameraSlot {
  const px = clamp(finiteOr(pointerX, 0.5), 0, 1);
  const py = clamp(finiteOr(pointerY, 0.5), 0, 1);
  const w = clamp(finiteOr(camW, 0.18), 0, 1);
  const h = clamp(finiteOr(camH, 0.18), 0, 1);
  const m = clamp(finiteOr(margin, DEFAULT_CAMERA_MARGIN), 0, 0.45);

  const mx = Math.min(m, Math.max(0, (1 - w) / 2));
  const my = Math.min(m, Math.max(0, (1 - h) / 2));
  const leftX = mx;
  const rightX = 1 - w - mx;
  const topY = my;
  const bottomY = 1 - h - my;

  const candidates: CameraSlot[] = [
    { x: rightX, y: bottomY, w, h },
    { x: leftX, y: bottomY, w, h },
    { x: rightX, y: topY, w, h },
    { x: leftX, y: topY, w, h },
  ];

  for (const slot of candidates) {
    if (!pointInSlot(px, py, slot)) {
      return slot;
    }
  }

  let farthest: CameraSlot = candidates[0] ?? { x: 0, y: 0, w, h };
  let bestDistSq = -1;
  for (const slot of candidates) {
    const dx = slot.x + slot.w / 2 - px;
    const dy = slot.y + slot.h / 2 - py;
    const distSq = dx * dx + dy * dy;
    if (distSq > bestDistSq) {
      bestDistSq = distSq;
      farthest = slot;
    }
  }
  return farthest;
}
