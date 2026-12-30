/** Pure layout, timing and recovery helpers for the floating camera preview window. No DOM or native imports. */

export type CameraShape = 'round' | 'square';
export type CameraSize = 's' | 'm' | 'l' | 'xl';
export type CameraCorner = 'top-left' | 'top-right' | 'bottom-left' | 'bottom-right';
export type CameraStatus = 'idle' | 'ready' | 'refused' | 'unplugged' | 'recording';

export interface CameraMonitor {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface CameraPoint {
  x: number;
  y: number;
}

export interface CameraConfig {
  shape: CameraShape;
  size: CameraSize;
  corner: CameraCorner;
  mirror: boolean;
}

export interface CameraChunkErrorOutcome {
  keepMainRecording: boolean;
  stopCamera: boolean;
  message: string;
}

export const CAMERA_SIZES: Record<CameraSize, number> = {
  s: 120,
  m: 180,
  l: 240,
  xl: 320,
};

export const CAMERA_SIZE_ORDER: readonly CameraSize[] = ['s', 'm', 'l', 'xl'];

export const CAMERA_CORNERS: readonly CameraCorner[] = ['top-left', 'top-right', 'bottom-left', 'bottom-right'];

export const DEFAULT_CAMERA_CONFIG: CameraConfig = {
  shape: 'round',
  size: 'm',
  corner: 'bottom-right',
  mirror: true,
};

/** Returns how many milliseconds after the main recording started the camera began, clamped at 0. */
export function cameraStartOffsetMs(mainStartedAtMs: number, cameraStartedAtMs: number): number {
  if (!Number.isFinite(mainStartedAtMs) || !Number.isFinite(cameraStartedAtMs)) return 0;
  const diff = cameraStartedAtMs - mainStartedAtMs;
  return diff > 0 ? diff : 0;
}

/** Places a square camera frame inside the requested monitor corner, honoring negative secondary offsets. */
export function cameraCornerPosition(corner: CameraCorner, monitor: CameraMonitor, sizePx: number, margin = 16): CameraPoint {
  const safeSize = Number.isFinite(sizePx) && sizePx > 0 ? sizePx : 0;
  const safeMargin = Number.isFinite(margin) && margin >= 0 ? margin : 0;

  switch (corner) {
    case 'top-left':
      return {
        x: monitor.x + safeMargin,
        y: monitor.y + safeMargin,
      };
    case 'top-right':
      return {
        x: monitor.x + monitor.width - safeSize - safeMargin,
        y: monitor.y + safeMargin,
      };
    case 'bottom-left':
      return {
        x: monitor.x + safeMargin,
        y: monitor.y + monitor.height - safeSize - safeMargin,
      };
    case 'bottom-right':
      return {
        x: monitor.x + monitor.width - safeSize - safeMargin,
        y: monitor.y + monitor.height - safeSize - safeMargin,
      };
  }
}

/** Describes the camera state in calm plain words, noting that camera trouble leaves the main recording whole. */
export function describeCameraStatus(status: CameraStatus): string {
  switch (status) {
    case 'idle':
      return 'Camera is off.';
    case 'ready':
      return 'Camera preview is ready.';
    case 'recording':
      return 'Camera is recording.';
    case 'refused':
      return 'Camera permission was refused. Your main recording stays whole.';
    case 'unplugged':
      return 'Camera was unplugged or unavailable. Your main recording stays whole.';
  }
}

/** Stops only the camera when a camera chunk fails so an active main recording finishes whole. */
export function cameraChunkErrorOutcome(isRecordingMain: boolean): CameraChunkErrorOutcome {
  if (isRecordingMain) {
    return {
      keepMainRecording: true,
      stopCamera: true,
      message: 'Camera stopped. Your main recording continues and stays whole.',
    };
  }
  return {
    keepMainRecording: false,
    stopCamera: true,
    message: 'Camera stopped. Check that it is connected and allowed, then try again.',
  };
}
