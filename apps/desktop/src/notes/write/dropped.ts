import { onBeforeUnmount, watch, type Ref } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import { call } from '@/lib/bridge';
import { dropped, openFiles } from '@/lib/store';
import { notebook } from '../notebook';

interface Target {
  /** Whether a note is open that can take something. */
  open: () => boolean;
  run: (action: () => Promise<void>, focus?: boolean) => Promise<void>;
  /** Puts words where the cursor is. */
  put: (words: string) => void;
  link: (raw: string) => boolean;
  said: (message: string) => void;
}
/** Files dropped on the window while a note is open: pictures come into the text, others are linked from the note. */
export function useDropped(visible: Ref<boolean>, to: Target) {
  function take(files: OpenedFile[]) {
    if (!to.open()) return void openFiles(files);
    void to.run(async () => {
      const refused: string[] = [];
      for (const file of files) {
        if (!file.handle) refused.push(file.name);
        else if (/\.(?:png|jpe?g|webp)$/i.test(file.name)) {
          try {
            const reference = await notebook<string>({ act: 'keepPicture', handle: file.handle });
            const words = file.name.replace(/\.\w+$/, '').replace(/[\\[\]<>`*_|\s]+/g, ' ');
            to.put('![' + words.trim() + '](' + reference + ')');
          } catch {
            refused.push(file.name);
          }
        } else {
          const id = await call('linkFile', { handle: file.handle }).catch(() => undefined);
          if (!id || !to.link(JSON.stringify({ version: 1, key: crypto.randomUUID(), id, name: file.name })))
            refused.push(file.name);
        }
      }
      const handles = files.map((f) => f.handle).filter(Boolean);
      void call('forget', { handles }).catch(() => undefined);
      if (refused.length)
        to.said(
          'Not added: ' +
            refused.slice(0, 3).join(', ') +
            (refused.length > 3 ? ' and ' + (refused.length - 3) + ' more' : '') +
            '. Use PNG, JPEG or WebP pictures up to 8 MB, and at most 100 links in a note.',
        );
    }, true);
  }
  watch(
    visible,
    (on) => {
      if (on) dropped.value = take;
      else if (dropped.value === take) dropped.value = null;
    },
    { immediate: true },
  );
  onBeforeUnmount(() => {
    if (dropped.value === take) dropped.value = null;
  });
}
