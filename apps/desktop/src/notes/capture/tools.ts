import { call, nativeCaptureCapabilities, nativeCaptureShot } from '@/lib/bridge';
import { application, support, takePicture, textOf, webview } from '@/lib/capture';
import { identify, settings } from '@/lib/store';
import { guess, lines, toTable, values } from '@/lib/markdown/paste';
import { MOST_COLUMNS } from '@/lib/markdown/table';
import { keepFile } from '../pictures';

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
  return readText(file.handle);
}
/** The words in a picture, read on this computer. */
export async function readText(handle: string) {
  const page = await call('recognise', {
    handle,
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
    // A screenshot stays sharp: it is only made smaller when it does not fit.
    const { reference } = await keepFile(file.handle, file.name, file.bytes);
    return '![Picture](' + reference + ')';
  } finally {
    await application.drop(shot.take).catch(() => undefined);
  }
}
