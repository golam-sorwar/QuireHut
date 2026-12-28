import { onBeforeUnmount, watch } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import { call } from '@/lib/bridge';
import { readText } from '../capture/tools';
import { notebook } from '../notebook';

const own = /assets\/[0-9a-f]{32}\.(?:png|jpeg|webp)/gi;
/** Pictures that were read or tried while the application is open. */
const done = new Set<string>();
/** Reads the words of a picture and keeps them for the search. */
export async function wordsOf(reference: string): Promise<string> {
  const file = await notebook<OpenedFile>({ act: 'openPicture', reference });
  try {
    const words = (await readText(file.handle)).trim();
    done.add(reference);
    void notebook({ act: 'pictureWords', reference, words }).catch(() => undefined);
    return words;
  } finally {
    void call('forget', { handles: [file.handle] }).catch(() => undefined);
  }
}
/** Reads the pictures of the open note one after the other once nobody has written for a while. */
export function useSeenPictures(changed: () => unknown, text: () => string | undefined) {
  let timer: ReturnType<typeof setTimeout> | undefined,
    turn = 0;
  async function read(mine: number) {
    for (const reference of new Set(text()?.match(own))) {
      if (done.has(reference)) continue;
      try {
        if (!(await notebook<boolean>({ act: 'pictureWords', reference }))) {
          if (mine !== turn) return;
          await wordsOf(reference);
        }
      } catch {
        // It can still be read by hand, where a message says what is missing.
      }
      done.add(reference);
      if (mine !== turn) return;
    }
  }
  const stop = () => {
    clearTimeout(timer);
    turn++;
  };
  watch(
    changed,
    () => {
      stop();
      timer = setTimeout(() => void read(turn), 4000);
    },
    { immediate: true },
  );
  onBeforeUnmount(stop);
}
