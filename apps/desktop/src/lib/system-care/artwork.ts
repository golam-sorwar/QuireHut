import { call } from '@/lib/bridge';

type Paint = (image: string) => void;
const pending = new Map<string, Set<Paint>>();
const maximum = 24;
let running = false;

// Only mounted rows share a request. Release the raster with its row instead of
// maintaining a second record of installed software after a review closes.
export function requestArtwork(token: string, paint: Paint) {
  if (!/^[0-9a-f]{16}$/.test(token)) return () => {};
  const listeners = pending.get(token) ?? new Set<Paint>();
  pending.set(token, listeners);
  listeners.add(paint);
  if (!running) {
    running = true;
    queueMicrotask(() => void drain());
  }
  return () => {
    listeners.delete(paint);
    if (!listeners.size && pending.get(token) === listeners) pending.delete(token);
  };
}

async function drain() {
  while (pending.size) {
    const batch = [...pending.entries()].slice(0, maximum);
    const tokens = batch.map(([token]) => token);
    try {
      const images = await call('careIcons', { tokens });
      for (const { token, dataUrl } of images) {
        const match = batch.find(([key]) => key === token);
        if (!match || dataUrl.length > 20000 || !/^data:image\/png;base64,[A-Za-z0-9+/]+=*$/.test(dataUrl)) continue;
        for (const paint of match[1]) paint(dataUrl);
      }
    } catch {
      // The inventory remains usable when the OS cannot provide artwork.
    } finally {
      for (const [token, listeners] of batch) {
        if (pending.get(token) === listeners) pending.delete(token);
      }
    }
  }
  running = false;
}
