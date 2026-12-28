import { reactive } from 'vue';
import { call } from '@/lib/bridge';
import { forget, tile } from '@/lib/tiles';
import { notebook } from '../notebook';
import type { Place } from './place';

/** The first page of a PDF as a picture in the notebook, so that its card needs the file only when someone opens it. */
export async function firstPage(handle: string): Promise<Pick<Place, 'pages' | 'preview'>> {
  try {
    const session = await call('open', { handle });
    try {
      if (session.info.type !== 'pdf') return {};
      const { pages } = session.info,
        page = pages[0];
      if (!page) return {};
      const scale = Math.min(480 / page.width, 640 / page.height);
      const canvas = await tile(
        {
          session: session.session,
          version: session.version,
          page: 0,
          x: 0,
          y: 0,
          w: Math.ceil(page.width * scale),
          h: Math.ceil(page.height * scale),
          scale,
        },
        () => true,
      );
      const preview = canvas && (await notebook<string>({ act: 'asset', data: canvas.toDataURL('image/jpeg', 0.85) }));
      return { pages: pages.length, ...(preview ? { preview } : {}) };
    } finally {
      forget(session.session);
      void call('close', { session: session.session }).catch(() => undefined);
    }
  } catch {
    // A file with a password or a fault gets a card without a picture. Opening it says what is wrong.
    return {};
  }
}

const shown = reactive(new Map<string, string>());
const asked = new Set<string>();
/** The kept picture of a card, once it was read. */
export function kept(place: Place): string | undefined {
  const { preview } = place;
  if (!preview) return;
  if (!asked.has(preview)) {
    if (asked.size >= 200) {
      asked.clear();
      shown.clear();
    }
    asked.add(preview);
    void notebook<string>({ act: 'image', reference: preview })
      .then((data) => /^data:image\/(?:png|jpeg|webp);base64,/.test(data) && shown.set(preview, data))
      .catch(() => undefined);
  }
  return shown.get(preview);
}
