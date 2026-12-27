import { call } from '@/lib/bridge';
import type { OpenedFile } from '@/bindings/OpenedFile';
import { parts } from '@/lib/sharing';
import type { ImageInfo } from '@/bindings/ImageInfo';
import type { HiddenItem } from '@/bindings/HiddenItem';

/** A filename hint is only a guard against choosing the wrong file. The
 * user must still select one file explicitly through a native picker/drop. */
export interface SelectionHint {
  name: string;
  bytes: number;
  kind: 'PDF' | 'Photo';
}
export function fitsHint(file: OpenedFile, hint?: SelectionHint) {
  return !hint || (file.name === hint.name && file.bytes === hint.bytes);
}

interface Signal {
  title: string;
  hint: string;
  count: number;
}
export interface Review {
  kind: 'PDF' | 'Photo';
  signals: Signal[];
  signed: boolean;
}

export function photoReview(info: Pick<ImageInfo, 'metadata' | 'hasGps' | 'taken'>): Review {
  const signals: Signal[] = [];
  if (info.hasGps) signals.push({ title: 'Location data', hint: 'Coordinates may identify a home or workplace.', count: 1 });
  if (info.taken) signals.push({ title: 'Capture time', hint: 'The picture may reveal when it was taken.', count: 1 });
  if (info.metadata.length)
    signals.push({
      title: 'Metadata entries',
      hint: 'Check details such as author, camera and software.',
      count: info.metadata.length,
    });
  return { kind: 'Photo', signals, signed: false };
}

export function pdfReview(items: HiddenItem[], signed: boolean): Review {
  return {
    kind: 'PDF',
    signed: signed || items.some((item) => item.part === 'signatures'),
    signals: items.map(({ part, count }) => ({ title: parts[part].name, hint: parts[part].about, count })),
  };
}

// A check releases all handles. Only an explicit handoff can transfer one to the copy tool.
export async function inspectCopy(
  current: () => boolean,
  accept?: (file: OpenedFile, review: Review) => boolean,
  received?: OpenedFile[],
  hint?: SelectionHint,
) {
  const files = received ?? (await call('pickFiles', { many: false, kinds: ['pdf', 'image'] }));
  if (!files.length) return null;
  let transferred = false;
  try {
    if (!current()) return null;
    const picked = files[0];
    if (files.length !== 1 || !picked?.handle || picked.error) throw new Error('Unavailable input');
    if (!fitsHint(picked, hint)) throw new Error('Different selection');
    const file = await call('inspect', { handle: picked.handle });
    if (!current()) return null;
    if (file.error || file.handle !== picked.handle || file.revision !== picked.revision) throw new Error('Unavailable input');
    if (hint && (!fitsHint(file, hint) || file.info?.type !== (hint.kind === 'PDF' ? 'pdf' : 'image')))
      throw new Error('Different selection');
    let review: Review;
    if (file.info?.type === 'image') review = photoReview(file.info);
    else if (file.info?.type === 'pdf') review = pdfReview(await call('hidden', { handle: picked.handle }), file.info.signed);
    else throw new Error('Unsupported input');
    if (!current()) return null;
    if (accept) transferred = accept(file, review);
    return review;
  } finally {
    const handles = files.map((item) => item.handle).filter(Boolean);
    if (!transferred && handles.length) await call('forget', { handles });
  }
}

export function compareReviews(first: Review, latest: Review) {
  if (latest.kind !== first.kind) return null;
  const titles = new Set([...first.signals, ...latest.signals].map((r) => r.title));
  return [...titles].map((title) => ({
    title,
    before: first.signals.find((r) => r.title === title)?.count ?? 0,
    after: latest.signals.find((r) => r.title === title)?.count ?? 0,
  }));
}
