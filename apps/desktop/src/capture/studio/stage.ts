/** Pure camera layout, aspect crop, timed overlay and cover projection helpers for Studio. No DOM or native imports. */

export type StageAspect = 'original' | 'wide' | 'square' | 'vertical';
export type CameraLayout = 'corner' | 'beside' | 'full' | 'hidden';
export type CoverMode = 'solid' | 'blur' | 'pixelate';
export type OverlayKind = 'text' | 'arrow' | 'cover';

export interface TimedOverlay {
  id: string;
  kind: OverlayKind;
  startMs: number;
  endMs: number;
  x: number;
  y: number;
  w: number;
  h: number;
  text?: string;
  mode?: CoverMode;
}

export interface StageRect {
  left: number;
  top: number;
  width: number;
  height: number;
}

export interface StageBox {
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface StageChoiceInfo<T extends string> {
  id: T;
  label: string;
  detail: string;
}

/** Solid cover is always the default so hidden content cannot leak through softness or block patterns. */
export const DEFAULT_COVER_MODE: CoverMode = 'solid';

export const STAGE_ASPECTS: readonly StageChoiceInfo<StageAspect>[] = [
  { id: 'original', label: 'Original', detail: 'Keeps the recorded frame shape.' },
  { id: 'wide', label: 'Wide 16:9', detail: 'Fits widescreen players and presentations.' },
  { id: 'square', label: 'Square 1:1', detail: 'Balanced shape for feeds and docs.' },
  { id: 'vertical', label: 'Vertical 9:16', detail: 'Fits phones and tall players.' },
];

export const CAMERA_LAYOUTS: readonly StageChoiceInfo<CameraLayout>[] = [
  { id: 'corner', label: 'Corner', detail: 'Keeps the camera tucked in a corner.' },
  { id: 'beside', label: 'Beside', detail: 'Places the camera next to the screen.' },
  { id: 'full', label: 'Full', detail: 'Shows only the camera at full frame.' },
  { id: 'hidden', label: 'Hidden', detail: 'Hides the camera track.' },
];

/** Solid cover is listed first so it is the clear default choice. */
export const COVER_MODES: readonly StageChoiceInfo<CoverMode>[] = [
  { id: 'solid', label: 'Solid cover', detail: 'Blocks the area completely so nothing shows through.' },
  { id: 'blur', label: 'Blur', detail: 'Softens details in the selected area.' },
  { id: 'pixelate', label: 'Pixelate', detail: 'Breaks the selected area into coarse blocks.' },
];

const ASPECT_RATIO: Record<Exclude<StageAspect, 'original'>, number> = {
  wide: 16 / 9,
  square: 1,
  vertical: 9 / 16,
};

function clamp(value: number, min: number, max: number): number {
  if (!Number.isFinite(value)) return min;
  if (value < min) return min;
  if (value > max) return max;
  return value;
}

function unitCoord(value: number): number {
  return Number.isFinite(value) ? clamp(value, 0, 1) : 0.5;
}

/** Returns the effective cover mode, defaulting to solid whenever none is set. */
export function resolveCoverMode(overlay: Pick<TimedOverlay, 'mode'>): CoverMode {
  return overlay.mode ?? DEFAULT_COVER_MODE;
}

/**
 * Computes a normalised crop rectangle `[0, 1] x [0, 1]` matching `aspect` for a frame of `srcW × srcH`
 * while guaranteeing that the normalised focus/click point `(focusX, focusY)` stays inside the crop.
 */
export function cropRectForAspect(srcW: number, srcH: number, aspect: StageAspect, focusX: number, focusY: number): StageRect {
  if (aspect === 'original' || !Number.isFinite(srcW) || !Number.isFinite(srcH) || srcW <= 0 || srcH <= 0) {
    return { left: 0, top: 0, width: 1, height: 1 };
  }

  const srcRatio = srcW / srcH;
  const targetRatio = ASPECT_RATIO[aspect];

  let width = 1;
  let height = 1;
  if (srcRatio > targetRatio) {
    width = clamp(targetRatio / srcRatio, 0, 1);
  } else if (srcRatio < targetRatio) {
    height = clamp(srcRatio / targetRatio, 0, 1);
  }

  const fx = unitCoord(focusX);
  const fy = unitCoord(focusY);

  // Clamping the centered origin keeps the crop inside [0, 1] while keeping (fx, fy) inside the crop.
  const left = clamp(fx - width / 2, 0, 1 - width);
  const top = clamp(fy - height / 2, 0, 1 - height);

  return { left, top, width, height };
}

/**
 * Projects a source-space cover box into zoomed viewport coordinates so the cover remains locked
 * to the exact underlying target during any zoom. Returns `null` only when completely outside the viewport.
 */
export function transformCoverDuringZoom(cover: StageBox, viewport: StageRect): StageBox | null {
  if (
    !Number.isFinite(cover.x) ||
    !Number.isFinite(cover.y) ||
    !Number.isFinite(cover.w) ||
    !Number.isFinite(cover.h) ||
    !Number.isFinite(viewport.left) ||
    !Number.isFinite(viewport.top) ||
    !Number.isFinite(viewport.width) ||
    !Number.isFinite(viewport.height) ||
    cover.w <= 0 ||
    cover.h <= 0 ||
    viewport.width <= 0 ||
    viewport.height <= 0
  ) {
    return null;
  }

  const vpLeft = viewport.left;
  const vpTop = viewport.top;
  const vpRight = viewport.left + viewport.width;
  const vpBottom = viewport.top + viewport.height;

  const interLeft = Math.max(cover.x, vpLeft);
  const interTop = Math.max(cover.y, vpTop);
  const interRight = Math.min(cover.x + cover.w, vpRight);
  const interBottom = Math.min(cover.y + cover.h, vpBottom);

  if (interRight <= interLeft || interBottom <= interTop) {
    return null;
  }

  const x = clamp((interLeft - vpLeft) / viewport.width, 0, 1);
  const y = clamp((interTop - vpTop) / viewport.height, 0, 1);
  const right = clamp((interRight - vpLeft) / viewport.width, 0, 1);
  const bottom = clamp((interBottom - vpTop) / viewport.height, 0, 1);
  const w = right - x;
  const h = bottom - y;

  if (w <= 0 || h <= 0) {
    return null;
  }

  return { x, y, w, h };
}

/** Returns overlays active at `timeMs` using half-open `[startMs, endMs)` timing windows. */
export function activeOverlaysAt(overlays: readonly TimedOverlay[], timeMs: number): TimedOverlay[] {
  if (!Number.isFinite(timeMs) || overlays.length === 0) {
    return [];
  }
  return overlays.filter(
    (item) =>
      Number.isFinite(item.startMs) &&
      Number.isFinite(item.endMs) &&
      item.endMs > item.startMs &&
      timeMs >= item.startMs &&
      timeMs < item.endMs,
  );
}
