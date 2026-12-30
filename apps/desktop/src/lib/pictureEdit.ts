import type { Area } from '@/bindings/Area';

export const pictureSide = 4096,
  noteBytes = 8 << 20,
  wordBytes = 1 << 20,
  wordPixels = 8_000_000;

/** Only errors with a remedy written for this dialog should be shown as they are. */
export class PictureEditError extends Error {}

/** The worker has already applied the camera orientation. The canvas may be smaller. */
export interface PictureInput {
  width: number;
  height: number;
  bytes: number;
  warning?: string;
  jpeg?: boolean;
  opaque?: boolean;
  /** Word accepts only PNG and also limits the height on the page. */
  wordWidth?: number;
}
export interface PictureCopy {
  data: string;
  bytes: number;
  width: number;
  height: number;
  wordWidth?: number;
}

export const pictureData = (file: Blob) =>
  new Promise<string>((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result));
    reader.onerror = reject;
    reader.readAsDataURL(file);
  });

/** Encode once. Applying the preview uses these very bytes, not a second rendering. */
export async function pictureCopy(
  source: HTMLCanvasElement,
  input: PictureInput,
  { x, y, w, h }: Area,
  percent: number,
  jpegQuality?: number,
): Promise<PictureCopy> {
  if (
    ![x, y, w, h, percent].every(Number.isInteger) ||
    x < 0 ||
    y < 0 ||
    w < 1 ||
    h < 1 ||
    x + w > source.width ||
    y + h > source.height ||
    Math.max(w, h) > pictureSide ||
    percent < 1 ||
    percent > 100
  )
    throw new PictureEditError('Keep the crop inside the picture.');
  const width = Math.max(1, Math.round((w * percent) / 100)),
    height = Math.max(1, Math.round((h * percent) / 100));
  let wordWidth = input.wordWidth;
  if (wordWidth !== undefined) {
    if (width * height > wordPixels) throw new PictureEditError('Reduce the copy to 8 million pixels or fewer.');
    // Match the inline drawing limit in words/picture.rs (9,525 units to a pixel).
    wordWidth = Math.min(wordWidth, Math.floor((9_500_000 * width) / (9525 * height)));
    if (wordWidth < 48) throw new PictureEditError('The crop is too tall for a Word page. Keep more of the width.');
  }
  const canvas = document.createElement('canvas');
  canvas.width = width;
  canvas.height = height;
  const at = canvas.getContext('2d');
  if (!at) throw new Error();
  at.imageSmoothingQuality = 'high';
  at.drawImage(source, x, y, w, h, 0, 0, width, height);
  const jpeg = input.opaque && wordWidth === undefined && jpegQuality !== undefined;
  const type = jpeg ? 'image/jpeg' : 'image/png';
  const blob = await new Promise<Blob | null>((done) => canvas.toBlob(done, type, jpeg ? jpegQuality / 100 : undefined));
  if (!blob?.size || blob.type !== type) throw new Error();
  const limit = wordWidth === undefined ? noteBytes : wordBytes;
  if (blob.size > limit) throw new PictureEditError(`The copy exceeds ${limit >> 20} MiB. Reduce its size and preview again.`);
  return { data: await pictureData(blob), bytes: blob.size, width, height, wordWidth };
}
