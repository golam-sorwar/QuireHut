import { call, draw, nativeCaptureCapabilities, nativeCaptureShot } from '@/lib/bridge';
import { application, support, takePicture, textOf, webview } from '@/lib/capture';
import { identify, settings } from '@/lib/store';
import { guess, lines, toTable, values } from '@/lib/markdown/paste';
import { MOST_COLUMNS } from '@/lib/markdown/table';
import { pastedPicture } from '../pictures';

export function pastedTable(text: string) {
  const divider = guess(text);
  if (!divider || text.length > 200000) return;
  const { rows, open, cut } = values(text, divider);
  const width = rows[0]?.length ?? 0;
  // Never drop later, wider columns or silently truncate a large paste.
  if (open || cut || width < 2 || width > MOST_COLUMNS || rows.some((r) => r.length !== width)) return;
  return lines(toTable(rows), '\n');
}

export async function pictureText() {
  const [file] = await call('pickFiles', { many: false, kinds: ['image'] });
  if (!file) return;
  const page = await call('recognise', {
    handle: file.handle,
    page: 0,
    languages: [...settings.ocrLanguages],
    profile: settings.ocrProfile,
    detect: true,
  });
  return textOf(page);
}

export async function captureMode() {
  if ((await nativeCaptureCapabilities())?.nativeAreaScreenshot) return 'area';
  return support(webview()).picture ? null : 'screen';
}

export async function screenshot(mode: 'area' | 'screen') {
  const shot =
    mode === 'area'
      ? await nativeCaptureShot({ mode: 'area', hideWindow: true, includePointer: false, label: 'Quick note' })
      : await takePicture(
          webview(),
          application,
          0,
          () => {},
          () => false,
        );
  if (!shot) return;
  try {
    const file = await identify(shot.file);
    if (file.error || file.info?.type !== 'image') throw Error();
    const { session } = await call('open', { handle: file.handle });
    try {
      const pixels = await draw('preview', { session, steps: [], max: 4096, extras: [] });
      const canvas = document.createElement('canvas');
      canvas.width = pixels.width;
      canvas.height = pixels.height;
      const ctx = canvas.getContext('2d');
      if (!ctx) throw Error();
      ctx.putImageData(new ImageData(pixels.data, pixels.width, pixels.height), 0, 0);
      const png = await new Promise<Blob>((resolve, reject) =>
        canvas.toBlob((blob) => (blob ? resolve(blob) : reject()), 'image/png'),
      );
      if (png.size > 8 * 1024 * 1024) throw Error();
      return await pastedPicture(new File([png], 'Screenshot.png', { type: 'image/png' }));
    } finally {
      await call('close', { session }).catch(() => undefined);
    }
  } finally {
    await application.drop(shot.take).catch(() => undefined);
  }
}
