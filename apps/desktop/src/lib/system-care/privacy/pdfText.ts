import type { SensitiveHit } from '@/bindings/SensitiveHit';
import { call } from '@/lib/bridge';
import { kinds } from '@/lib/sharing';
import { fitsHint, type SelectionHint } from './sharing';

export const maxMiB = 25;
export const maxPages = 100;
export const choices = kinds.filter(([kind]) => kind !== 'term');

// The existing PDF reader returns text, context and locations for Redact.
// Only fixed categories and counts may enter this room's reactive state.
export function privateCounts(hits: readonly Pick<SensitiveHit, 'kind'>[]) {
  return choices.flatMap(([kind, label]) => {
    const count = hits.filter((item) => item.kind === kind).length;
    return count ? [{ label, count }] : [];
  });
}

export async function inspectText(current: () => boolean, hint?: SelectionHint) {
  if (!current() || (hint && hint.kind !== 'PDF')) return;
  const files = await call('pickFiles', { many: false, kinds: ['pdf'] });
  if (!files.length) return;
  try {
    if (!current()) return;
    const picked = files[0];
    if (
      files.length !== 1 ||
      !picked?.handle ||
      picked.error ||
      !fitsHint(picked, hint) ||
      !Number.isSafeInteger(picked.bytes) ||
      picked.bytes <= 0 ||
      picked.bytes > maxMiB * 1024 ** 2
    )
      throw new Error('Unsupported selection');
    const file = await call('inspect', { handle: picked.handle });
    if (!current()) return;
    if (
      file.error ||
      file.handle !== picked.handle ||
      picked.revision !== file.revision ||
      picked.bytes !== file.bytes ||
      !fitsHint(file, hint) ||
      file.info?.type !== 'pdf' ||
      file.info.encrypted ||
      !file.info.pages.length ||
      file.info.pages.length > maxPages
    )
      throw new Error('Unsupported PDF');
    const counts = privateCounts(
      await call('sensitive', {
        handle: file.handle,
        kinds: choices.map(([kind]) => kind),
        terms: [],
      }),
    );
    if (current()) return counts;
  } finally {
    const handles = files.map((item) => item.handle).filter(Boolean);
    if (handles.length) await call('forget', { handles });
  }
}
