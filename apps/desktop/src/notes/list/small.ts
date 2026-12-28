import { notebook } from '../notebook';

const size = 96;
const known = new Map<string, Promise<string>>();
let last: Promise<unknown> = Promise.resolve();
/** A small copy of a picture from the notebook, or nothing when it cannot be shown. One is made after the other, so that
 * a list with many large pictures needs the memory of one. */
export function small(reference: string): Promise<string> {
  let made = known.get(reference);
  if (!made) {
    made = last.then(() => make(reference)).catch(() => '');
    last = made;
    // A picture that could not be shown now may be there the next time.
    void made.then((data) => {
      if (!data) known.delete(reference);
    });
    if (known.size >= 600) known.delete(known.keys().next().value!);
    known.set(reference, made);
  }
  return made;
}
async function make(reference: string): Promise<string> {
  const data = await notebook<string>({ act: 'image', reference });
  if (!/^data:image\/(?:png|jpeg|webp);base64,/.test(data)) return '';
  const image = new Image();
  image.src = data;
  await image.decode();
  const { naturalWidth: w, naturalHeight: h } = image,
    side = Math.min(w, h);
  if (!side) return '';
  const sheet = document.createElement('canvas');
  sheet.width = sheet.height = size;
  const pen = sheet.getContext('2d');
  if (!pen) return '';
  pen.drawImage(image, (w - side) / 2, (h - side) / 2, side, side, 0, 0, size, size);
  return sheet.toDataURL('image/webp', 0.8);
}
