import type { OpenedFile } from '@/bindings/OpenedFile';
import { call, draw } from '@/lib/bridge';
import { note } from '@/lib/format';
import { noteBytes as MOST, pictureData, PictureEditError, pictureSide as SIDE, type PictureInput } from '@/lib/pictureEdit';
import { notebook } from './notebook';

// Only a picture in the notebook's own assets folder can be opened.
export const local = /^assets\/[a-zA-Z0-9_-]+\.(?:png|jpe?g|webp)$/i;
export async function picture(box: HTMLElement, asset: { address: string }, alt: string) {
  const reference = asset.address;
  box.textContent = alt || 'Picture';
  if (!local.test(reference)) return;
  try {
    const data = await notebook<string>({ act: 'image', reference });
    if (!/^data:image\/(?:png|jpeg|webp);base64,/.test(data)) throw new Error();
    const image = document.createElement('img');
    image.alt = alt;
    image.src = data;
    box.replaceChildren(image);
  } catch {
    box.textContent = 'Picture unavailable. Check the assets folder.';
  }
}
/** What the notebook can copy byte for byte. */
const plain = ['image/png', 'image/jpeg', 'image/webp'];
export async function store(data: string) {
  const reference = await notebook<string>({ act: 'asset', data });
  if (!local.test(reference)) throw new Error();
  return reference;
}
function opaque(px: Uint8ClampedArray) {
  for (let i = 3; i < px.length; i += 4) if (px[i]! < 255) return false;
  return true;
}
export interface Kept {
  reference: string;
  converted?: { reduced: boolean; jpeg: boolean; firstOnly: boolean };
}
export type NamedPicture = Kept & { name: string };
export const several = (list: string[]) =>
  list.slice(0, 3).join(', ') + (list.length > 3 ? ' and ' + (list.length - 3) + ' more' : '');

/** Say what changed only for pictures that were actually converted. */
export function pictureNotice(kept: NamedPicture[]): string {
  const small: string[] = [],
    same: string[] = [];
  for (const { name, converted } of kept) {
    if (converted) (converted.reduced ? small : same).push(name);
  }
  if (!small.length && !same.length) return '';
  const lines: string[] = [];
  if (small.length) lines.push('Added as a smaller copy: ' + several(small) + '.');
  if (same.length) lines.push('Added as a still copy: ' + several(same) + '.');
  if (kept.some((p) => p.converted?.firstOnly)) lines.push('Only the first frame or page is kept, without animation.');
  if (kept.some((p) => p.converted?.jpeg)) lines.push('JPEG can lose detail.');
  lines.push('Camera details are left out. Originals stay unchanged.');
  return lines.join(' ');
}

/** A copy that fits: as JPEG, or as PNG when parts of it are clear. */
async function converted(
  source: ImageBitmap | HTMLCanvasElement,
  original: { width: number; height: number; frames?: number } = source,
): Promise<Kept> {
  const { width, height } = source;
  let scale = Math.min(1, SIDE / Math.max(width, height));
  for (let turn = 0; turn < 6; turn++, scale *= 0.7) {
    const canvas = document.createElement('canvas');
    canvas.width = Math.max(1, Math.round(width * scale));
    canvas.height = Math.max(1, Math.round(height * scale));
    const at = canvas.getContext('2d');
    if (!at) break;
    at.imageSmoothingQuality = 'high';
    at.drawImage(source, 0, 0, canvas.width, canvas.height);
    const type = opaque(at.getImageData(0, 0, canvas.width, canvas.height).data) ? 'image/jpeg' : 'image/png';
    const blob = await new Promise<Blob | null>((done) => canvas.toBlob(done, type, 0.9));
    if (blob && blob.type === type && blob.size <= MOST)
      return {
        reference: await store(await pictureData(blob)),
        converted: {
          reduced: canvas.width < original.width || canvas.height < original.height,
          jpeg: type === 'image/jpeg',
          // A clipboard bitmap has no frame count. Say what the copy can keep, not that the input was animated.
          firstOnly: original.frames !== 1,
        },
      };
  }
  throw new Error();
}
export async function keep(file: File): Promise<Kept> {
  if (plain.includes(file.type) && file.size <= MOST) return { reference: await store(await pictureData(file)) };
  const image = await createImageBitmap(file);
  try {
    return await converted(image);
  } finally {
    image.close();
  }
}
/** The same for a file that was dropped, in any kind that QuireHut opens. */
export async function keepFile(handle: string, name: string, bytes: number): Promise<Kept> {
  if (/\.(?:png|jpe?g|webp)$/i.test(name) && bytes <= MOST)
    return { reference: await notebook<string>({ act: 'keepPicture', handle }) };
  const canvas = document.createElement('canvas');
  return converted(canvas, await render(handle, canvas, false));
}
async function render(handle: string, canvas: HTMLCanvasElement, editing: boolean): Promise<PictureInput & { frames: number }> {
  const { session, info, bytes } = await call('open', { handle });
  try {
    if (info.type !== 'image') throw new Error();
    if (editing && info.frames !== 1) throw new PictureEditError('Only still pictures can be cropped and compressed.');
    const px = await draw('preview', { session, steps: [], max: SIDE, extras: [] });
    canvas.width = px.width;
    canvas.height = px.height;
    const at = canvas.getContext('2d');
    if (!at) throw new Error();
    at.putImageData(new ImageData(px.data, px.width, px.height), 0, 0);
    return {
      width: info.width,
      height: info.height,
      frames: info.frames,
      bytes,
      opaque: editing && opaque(px.data),
      jpeg: info.format === 'jpeg',
      warning: editing ? px.warnings.map(note).join(' ') : undefined,
    };
  } finally {
    void call('close', { session }).catch(() => undefined);
  }
}
export async function forEditing(reference: string, canvas: HTMLCanvasElement) {
  if (!local.test(reference)) throw new Error();
  const { handle } = await notebook<OpenedFile>({ act: 'openPicture', reference });
  try {
    return await render(handle, canvas, true);
  } finally {
    void call('forget', { handles: [handle] }).catch(() => undefined);
  }
}
export async function pastedPicture(file: File): Promise<string> {
  return '![Picture](' + (await keep(file)).reference + ')';
}

/** Pictures of one open note, kept so that writing beside them does not load them again. Never one from outside. */
export function figure() {
  const known = new Map<string, string>();
  return (box: HTMLElement, reference: string, alt: string) => {
    const show = (data: string) => {
      const image = document.createElement('img');
      image.alt = alt;
      image.src = data;
      image.draggable = false;
      box.replaceChildren(image);
    };
    box.title = alt;
    const data = known.get(reference);
    if (data) return show(data);
    if (!local.test(reference)) {
      box.textContent =
        'Picture is not in this notebook: ' + (reference.startsWith('data:') ? 'built into the text' : reference.slice(0, 200));
      return;
    }
    void picture(box, { address: reference }, alt).then(() => {
      const src = box.querySelector('img')?.src;
      if (!src) return;
      if (known.size >= 40) known.delete(known.keys().next().value!);
      known.set(reference, src);
    });
  };
}
