import { call, draw } from '@/lib/bridge';
import { notebook } from './notebook';

// Only a picture in the notebook's own assets folder can be opened.
const local = /^assets\/[a-zA-Z0-9_-]+\.(?:png|jpe?g|webp)$/i;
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
/** What the notebook takes as it is. A larger or another picture is copied smaller, and the file stays as it was. */
const MOST = 8 * 1024 * 1024,
  SIDE = 4096;
const plain = ['image/png', 'image/jpeg', 'image/webp'];
const text = (file: Blob) =>
  new Promise<string>((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result));
    reader.onerror = reject;
    reader.readAsDataURL(file);
  });
async function store(data: string) {
  const reference = await notebook<string>({ act: 'asset', data });
  if (!local.test(reference)) throw new Error();
  return reference;
}
/** A copy that fits: as JPEG, or as PNG when parts of it are clear. */
export async function smaller(source: CanvasImageSource, width: number, height: number): Promise<string> {
  let scale = Math.min(1, SIDE / Math.max(width, height));
  for (let turn = 0; turn < 6; turn++, scale *= 0.7) {
    const canvas = document.createElement('canvas');
    canvas.width = Math.max(1, Math.round(width * scale));
    canvas.height = Math.max(1, Math.round(height * scale));
    const at = canvas.getContext('2d');
    if (!at) break;
    at.imageSmoothingQuality = 'high';
    at.drawImage(source, 0, 0, canvas.width, canvas.height);
    const px = at.getImageData(0, 0, canvas.width, canvas.height).data;
    let clear = false;
    for (let i = 3; i < px.length && !clear; i += 4) clear = px[i]! < 255;
    const type = clear ? 'image/png' : 'image/jpeg';
    const blob = await new Promise<Blob | null>((done) => canvas.toBlob(done, type, 0.9));
    if (blob && blob.type === type && blob.size <= MOST) return text(blob);
  }
  throw new Error();
}
export interface Kept {
  reference: string;
  /** The notebook has a smaller copy than the file. */
  smaller: boolean;
}
export async function keep(file: File): Promise<Kept> {
  if (plain.includes(file.type) && file.size <= MOST) return { reference: await store(await text(file)), smaller: false };
  const image = await createImageBitmap(file);
  try {
    return { reference: await store(await smaller(image, image.width, image.height)), smaller: true };
  } finally {
    image.close();
  }
}
/** The same for a file that was dropped, in any kind that QuireHut opens. */
export async function keepFile(handle: string, name: string, bytes: number): Promise<Kept> {
  if (/\.(?:png|jpe?g|webp)$/i.test(name) && bytes <= MOST)
    return { reference: await notebook<string>({ act: 'keepPicture', handle }), smaller: false };
  const { session, info } = await call('open', { handle });
  try {
    if (info.type !== 'image') throw new Error();
    const px = await draw('preview', { session, steps: [], max: SIDE, extras: [] });
    const canvas = document.createElement('canvas');
    canvas.width = px.width;
    canvas.height = px.height;
    canvas.getContext('2d')?.putImageData(new ImageData(px.data, px.width, px.height), 0, 0);
    return { reference: await store(await smaller(canvas, px.width, px.height)), smaller: true };
  } finally {
    void call('close', { session }).catch(() => undefined);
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
