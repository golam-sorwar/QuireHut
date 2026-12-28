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
