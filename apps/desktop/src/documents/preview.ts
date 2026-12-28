import { shallowReactive } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { Session } from '@/bindings/Session';
import { tile } from '@/lib/tiles';
import { settings } from '@/lib/store';

export const covers = shallowReactive(new Map<string, string>());
// Never open files in the background. Keep only the small first pages seen during this visit.
export async function rememberCover(file: OpenedFile, s: Session, wanted: () => boolean) {
  const first = s.info.type === 'pdf' && s.info.pages[0];
  if (!first || !file.revision || !settings.keepRecents) return;
  const scale = Math.min(96 / first.width, 120 / first.height);
  const image = await tile(
    {
      session: s.session,
      version: s.version,
      page: 0,
      x: 0,
      y: 0,
      w: Math.ceil(first.width * scale),
      h: Math.ceil(first.height * scale),
      scale,
    },
    wanted,
  );
  if (!image || !wanted() || !settings.keepRecents) return;
  covers.set(file.revision, image.toDataURL());
  if (covers.size > 32) covers.delete(covers.keys().next().value!);
}
