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
export async function pastedPicture(file: File): Promise<string> {
  const data = await new Promise<string>((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result));
    reader.onerror = reject;
    reader.readAsDataURL(file);
  });
  const reference = await notebook<string>({ act: 'asset', data });
  if (!local.test(reference)) throw new Error();
  return '![Picture](' + reference + ')';
}
