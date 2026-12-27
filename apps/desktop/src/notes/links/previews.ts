import { shallowReactive, watch } from 'vue';
import type { Session } from '@/bindings/Session';
import { tile } from '@/lib/tiles';
import { settings } from '@/lib/store';
import type { Place } from './place';

type Picture = { image?: string; rows?: string[][] };
const cache = shallowReactive(new Map<string, Picture>());
const key = (place: Place) => place.id + place.key;
export const picture = (place: Place) => cache.get(key(place));
watch(
  () => settings.keepRecents,
  (keep) => {
    if (!keep) cache.clear();
  },
);

// Small pictures come from the already open page or cells, never by reopening a linked file in the background.
export async function remember(place: Place, session?: Session, rows?: string[][]) {
  if (!settings.keepRecents) return;
  const page = place.page && session?.info.type === 'pdf' && session.info.pages[place.page - 1];
  if (session && page) {
    const scale = Math.min(128 / page.width, 144 / page.height);
    const canvas = await tile(
      {
        session: session.session,
        version: session.version,
        page: place.page! - 1,
        x: 0,
        y: 0,
        w: Math.ceil(page.width * scale),
        h: Math.ceil(page.height * scale),
        scale,
      },
      () => settings.keepRecents,
    );
    if (!canvas || !settings.keepRecents) return;
    cache.set(key(place), { image: canvas.toDataURL() });
  } else if (rows?.length) {
    cache.set(key(place), { rows: rows.slice(0, 2).map((row) => row.slice(0, 3).map((value) => value.slice(0, 28))) });
  }
  if (cache.size > 32) cache.delete(cache.keys().next().value!);
}
