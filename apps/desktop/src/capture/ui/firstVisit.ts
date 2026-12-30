/** First-visit state, per-OS permission notes and suggested shortcuts for Capture. */

export const FIRST_VISIT_STORAGE_KEY = 'quirehut.capture.first-visit-done.v1';

const DONE_VALUE = '1';

export type CaptureOs = 'macos' | 'windows' | 'linux' | 'other';

export type StorageLike = Pick<Storage, 'getItem' | 'setItem'>;

export interface SuggestedShortcut {
  id: string;
  label: string;
  keys: string;
}

export const PERMISSION_NOTES: Record<CaptureOs, string> = {
  macos:
    'macOS asks for Screen Recording permission before capturing other windows or recording video. You can allow it in System Settings → Privacy & Security → Screen Recording.',
  windows:
    'Windows usually needs no extra permission to capture your screen. If you record audio, allow microphone access in Settings → Privacy & security → Microphone.',
  linux:
    'On Wayland, your desktop asks you to pick a screen or window each time you capture. Allow microphone access if you record sound.',
  other:
    'Your system may ask for permission before capturing the screen or recording sound. You can change that in your system settings at any time.',
};

const SHORTCUT_DEFS = [
  { id: 'global-capture-area', label: 'Capture an area', combo: 'Mod+Shift+Alt+1' },
  { id: 'global-capture-window', label: 'Capture a window', combo: 'Mod+Shift+Alt+2' },
  { id: 'global-capture-screen', label: 'Capture a screen', combo: 'Mod+Shift+Alt+3' },
  { id: 'global-capture-record', label: 'Start or stop recording', combo: 'Mod+Shift+Alt+4' },
  { id: 'global-capture-text', label: 'Capture text', combo: 'Mod+Shift+Alt+5' },
] as const;

function resolveStorage(storage?: StorageLike | null): StorageLike | null {
  if (storage !== undefined) return storage;
  try {
    return typeof globalThis !== 'undefined' && 'localStorage' in globalThis ? globalThis.localStorage : null;
  } catch {
    return null;
  }
}

export function detectCaptureOs(platform?: string): CaptureOs {
  const value = platform ?? (typeof navigator !== 'undefined' ? navigator.platform : '');
  if (/mac|iphone|ipad|ipod/i.test(value)) return 'macos';
  if (/win/i.test(value)) return 'windows';
  if (/linux|x11/i.test(value)) return 'linux';
  return 'other';
}

export function formatShortcutForOs(combo: string, os: CaptureOs): string {
  if (os === 'macos') {
    return combo.replace('Mod+', '⌘').replace('Shift+', '⇧').replace('Alt+', '⌥');
  }
  return combo.replace('Mod+', 'Ctrl+');
}

export function suggestedCaptureShortcuts(os: CaptureOs): SuggestedShortcut[] {
  return SHORTCUT_DEFS.map((item) => ({
    id: item.id,
    label: item.label,
    keys: formatShortcutForOs(item.combo, os),
  }));
}

/** Returns true only when storage is readable and the first-visit screen has not been dismissed. */
export function shouldShowFirstVisit(storage?: StorageLike | null): boolean {
  const target = resolveStorage(storage);
  if (!target) return false;
  try {
    return target.getItem(FIRST_VISIT_STORAGE_KEY) !== DONE_VALUE;
  } catch {
    // Skip the prompt if storage cannot be read instead of showing it on every visit.
    return false;
  }
}

/** Marks the first-visit screen as completed without throwing if storage is unavailable. */
export function markFirstVisitDone(storage?: StorageLike | null): void {
  const target = resolveStorage(storage);
  if (!target) return;
  try {
    target.setItem(FIRST_VISIT_STORAGE_KEY, DONE_VALUE);
  } catch {
    // Ignore storage errors so dismissing always lets the person continue.
  }
}
