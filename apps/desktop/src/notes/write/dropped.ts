import { onBeforeUnmount, shallowRef, watch, type Ref } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import { remembered } from '@/components/work/panels';
import { call } from '@/lib/bridge';
import { dropped, openFiles } from '@/lib/store';
import { keepCopy, noOriginal } from '../links/copy';
import { firstPage } from '../links/firstPage';
import { notebook, problem } from '../notebook';
import { keepFile, pictureNotice, several, type NamedPicture } from '../pictures';

/** What becomes of a file that holds words: its content in the note, a card that opens the original or a copy
 * in the notebook, or a note of its own. */
export type Way = 'content' | 'attach' | 'copy' | 'notes';
/** The answer that a person gave for all files, or `ask`. */
export const usualWay = () => remembered<string>('notes.files', 'ask');
const pictures = /\.(?:png|jpe?g|webp|heic|heif|avif|tiff?|bmp|gif)$/i;
const words = /\.(?:docx|xlsx|xlsm|ods|csv|tsv|pptx|html?|txt|md)$/i;

interface Target {
  /** Whether a note is open that can take something. */
  open: () => boolean;
  run: (action: () => Promise<void>, focus?: boolean) => Promise<void>;
  /** Puts words where the cursor is. */
  put: (words: string) => void | boolean;
  /** Puts the content of a file below the line with the cursor, apart from the words around it. */
  block: (words: string) => void;
  link: (raw: string) => boolean;
  said: (message: string) => void;
  /** Makes a note of each file. */
  apart: (handles: string[]) => Promise<void>;
}
/** The content of a file as the Markdown of a note. Its pictures are in the notebook then. */
export async function contents(handle: string) {
  return notebook<{ text: string; leftOut: string[] }>({ act: 'contents', handle });
}
/** Files dropped on the window while a note is open: pictures come into the text, a PDF becomes a card, and a person says
 * what becomes of the others. */
export function useDropped(visible: Ref<boolean>, to: Target) {
  /** Files that wait for an answer. */
  const asking = shallowRef<OpenedFile[]>();
  // The pictures and the later answer to the question belong to the same drop.
  let earlier: string[] = [];
  const forget = (files: OpenedFile[]) => {
    const handles = files.map((f) => f.handle).filter(Boolean);
    if (handles.length) void call('forget', { handles }).catch(() => undefined);
  };
  function take(files: OpenedFile[]) {
    if (!to.open()) return void openFiles(files);
    const usual = usualWay().value,
      open = files.filter((f) => f.handle && words.test(f.name));
    if (!open.length || usual !== 'ask') return add(files, usual === 'content' || usual === 'copy' ? usual : 'attach');
    dismiss();
    asking.value = open;
    earlier = [];
    const rest = files.filter((f) => !open.includes(f));
    if (rest.length) add(rest, 'attach', earlier);
  }
  function pick(way: Way, always: boolean) {
    const files = asking.value ?? [];
    asking.value = undefined;
    if (always) usualWay().value = way;
    add(files, way, earlier, true);
  }
  function dismiss() {
    forget(asking.value ?? []);
    asking.value = undefined;
  }
  /** How many groups of files are being added or wait for that, and the last of them. */
  let waiting = 0,
    last = Promise.resolve();
  // An answer can come while the pictures of the same drop are still being added. It waits for them then,
  // because a note takes one thing at a time and would not take the answer at all.
  function add(files: OpenedFile[], way: Way, report: string[] = [], asked = false) {
    const next = () => begin(files, way, asked, report);
    // The Notes view shows a failure itself. One group that fails must not hold back the next.
    last = (waiting++ ? last.then(next) : next()).catch(() => undefined);
  }
  async function begin(files: OpenedFile[], way: Way, asked: boolean, report: string[]) {
    let began = false;
    const taken = to.run(async () => {
      began = true;
      const refused: string[] = [],
        left: string[] = [],
        linked: string[] = [],
        kept: NamedPicture[] = [];
      let unclear = false;
      try {
        if (way === 'notes') return await to.apart(files.map((f) => f.handle));
        for (const file of files) {
          try {
            if (!file.handle) throw new Error();
            if (pictures.test(file.name)) {
              const picture = await keepFile(file.handle, file.name, file.bytes);
              const name = file.name.replace(/\.\w+$/, '').replace(/[\\[\]<>`*_|\s]+/g, ' ');
              if (to.put('![' + name.trim() + '](' + picture.reference + ')') === false) throw new Error();
              kept.push({ name: file.name, ...picture });
            } else if (way === 'content' && words.test(file.name)) {
              const { text, leftOut } = await contents(file.handle);
              to.block(text.trim());
              left.push(...leftOut);
            } else {
              const copy = way === 'copy' ? await keepCopy(file.handle) : undefined;
              const id = copy ? noOriginal : await call('linkFile', { handle: file.handle });
              const look = /\.pdf$/i.test(file.name) ? await firstPage(file.handle) : {};
              if (!to.link(JSON.stringify({ version: 1, key: crypto.randomUUID(), id, name: file.name, copy, ...look })))
                throw new Error();
              if (!asked && !copy) linked.push(file.name);
            }
          } catch (e) {
            // The reason can begin with the name of the file.
            if (way === 'content' && words.test(file.name))
              refused.push(
                file.name +
                  ' (' +
                  problem(e)
                    .replace(/^[^:]*\.\w+: /, '')
                    .replace(/\.$/, '') +
                  ')',
              );
            else {
              refused.push(file.name);
              unclear = true;
            }
          }
        }
      } finally {
        forget(files);
      }
      if (refused.length)
        report.push(
          'Not added: ' +
            several(refused) +
            (unclear ? '. Check that the file opens in QuireHut. A note can have up to 100 links.' : '.'),
        );
      if (left.length) report.push('Left out: ' + several(left));
      if (linked.length)
        report.push(
          'Linked, not copied: ' +
            several(linked) +
            '. Moving the original can break the link. Choose Copy into the notebook under the note to keep a copy.',
        );
      const notice = pictureNotice(kept);
      if (notice) report.push(notice);
      if (report.length) to.said(report.join(' '));
    }, true);
    await taken.finally(() => waiting--);
    if (began) return;
    // The note was doing something else, or its words could not be saved. Never leave that unsaid.
    forget(files);
    report.push('Not added: ' + several(files.map((f) => f.name)) + '. The note was not ready. Add again.');
    to.said(report.join(' '));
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
    dismiss();
    if (dropped.value === take) dropped.value = null;
  });
  return { asking, take, pick, dismiss };
}
