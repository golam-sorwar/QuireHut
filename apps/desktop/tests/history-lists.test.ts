import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { HistoryItem } from '@/bindings/HistoryItem';
import type { OpenedFile } from '@/bindings/OpenedFile';
import { call } from '@/lib/bridge';
import * as store from '@/lib/store';

const file = (name: string) => ({ handle: name, name, bytes: 1, info: null }) as unknown as OpenedFile;
const item = (name: string): HistoryItem => ({ id: name, name, folder: 'Work', at: 1, what: 'opened', file: file(name) });
const settled = () => new Promise((r) => setTimeout(r, 5));

/** What the native side has on its list, and every request the page made. */
let kept: HistoryItem[] = [];
let asked: { do: string; [k: string]: unknown }[] = [];
let answers: Record<string, () => unknown> = {};
let tell: (events: unknown[]) => void = () => undefined;
const reads = () => asked.filter((c) => c.do === 'history').length;
const names = () => store.history.value.map((h) => h.name);

vi.stubGlobal('fetch', async (where: string, o: { body: string }) => {
  if (where === '/events') return { json: () => new Promise((r) => (tell = r)) };
  const c = JSON.parse(o.body) as (typeof asked)[number];
  asked.push(c);
  try {
    const value = c.do in answers ? await answers[c.do]!() : c.do === 'history' ? [...kept] : c.do === 'settings' ? {} : null;
    return { ok: true, json: async () => value };
  } catch (e) {
    return { ok: false, json: async () => e };
  }
});
const tool = (kind: string, more: object = {}) => call('runTool', { kind, handles: ['h'], params: {}, ...more });

let started = false;
beforeEach(async () => {
  if (!started) await store.start();
  started = true;
  store.tabs.splice(1);
  store.activeId.value = 'home';
  store.settings.keepRecents = true;
  store.notices.splice(0);
  answers = {};
  kept = [];
  await store.refreshHistory();
  await settled();
  asked = [];
});

describe('lists of opened and saved files', () => {
  it('shows a spreadsheet and a document as soon as they are open', async () => {
    kept = [item('orders.xlsx')];
    await tool('table.open');
    await settled();
    expect(names()).toEqual(['orders.xlsx']);
    kept = [item('letter.docx'), ...kept];
    await tool('words.read');
    await settled();
    expect(names()).toEqual(['letter.docx', 'orders.xlsx']);
  });
  it('shows a file as soon as a copy of it is saved', async () => {
    for (const kind of ['sheet.edit', 'table.csv', 'table.xlsx', 'words.save', 'words.letters']) {
      kept = [item(kind)];
      await tool(kind, { saveGrant: 'g' });
      await settled();
      expect(names()).toEqual([kind]);
    }
    kept = [item('edited.pdf')];
    await call('saveSession', { session: 's', grant: 'g', replaceOriginal: false });
    await settled();
    expect(names()).toEqual(['edited.pdf']);
  });
  it('does not read the list again while a sheet is scrolled or when opening fails', async () => {
    for (const kind of ['table.preview', 'table.window', 'table.cell', 'table.summary', 'words.pages']) await tool(kind);
    await call('runTool', { kind: 'words.read', handles: [], params: {} });
    answers.runTool = () => Promise.reject({ code: 'damaged' });
    await expect(tool('table.open')).rejects.toThrow();
    await settled();
    expect(reads()).toBe(0);
  });
  it('asks for nothing while the history is turned off', async () => {
    store.settings.keepRecents = false;
    kept = [item('orders.xlsx')];
    await tool('table.open');
    store.openTool('data-studio');
    await settled();
    expect(reads()).toBe(0);
    expect(names()).toEqual([]);
    store.settings.keepRecents = true;
    await store.refreshHistory();
    expect(names()).toEqual(['orders.xlsx']);
  });
  it('reads the list again when the start page of a studio comes to the front', async () => {
    for (const id of ['data-studio', 'document-studio', 'markdown-studio']) {
      kept = [item(id)];
      store.openTool(id);
      await settled();
      expect(names()).toEqual([id]);
      store.activeId.value = 'home';
      await settled();
      kept = [];
      store.activeId.value = store.tabs.at(-1)!.id;
      await settled();
      expect(names()).toEqual([]);
    }
  });
  it('shows a result that a task saved while the history is on screen', async () => {
    store.show('history');
    await settled();
    kept = [item('small.pdf')];
    tell([
      { type: 'job', data: { job: 'j', index: 0, item: { state: 'completed', outputs: [] }, state: 'completed', sequence: 1 } },
    ]);
    await settled();
    expect(names()).toEqual(['small.pdf']);
  });
  it('never lets a slow older answer replace a newer one', async () => {
    let release: () => void = () => undefined;
    answers.history = () => {
      const seen = [...kept];
      return new Promise((r) => (release = () => r(seen)));
    };
    const first = store.refreshHistory();
    await settled();
    const slow = release;
    delete answers.history;
    kept = [item('new.csv')];
    const second = store.refreshHistory();
    slow();
    await Promise.all([first, second]);
    expect(names()).toEqual(['new.csv']);
    answers.history = () => new Promise((r) => (release = () => r([...kept])));
    const third = store.refreshHistory();
    await settled();
    store.settings.keepRecents = false;
    release();
    await third;
    expect(names()).toEqual([]);
  });
});

describe('opening a file of the history again', () => {
  const back = async (name: string, info: unknown = null) => {
    asked = [];
    answers.inspect = () => ({ ...file(name), info });
    answers.open = () => ({ session: name, warnings: [] });
    await store.reopen({ ...item(name), file: file(name) });
    const t = store.active.value;
    return t.kind === 'tool' ? t.tool : t.kind;
  };
  it('uses the workspace that shows its kind', async () => {
    for (const name of ['a.csv', 'b.tsv', 'c.xlsx', 'd.XLSM', 'e.ods']) expect(await back(name)).toBe('data-studio');
    for (const name of ['a.docx', 'b.odt', 'c.txt', 'd.rtf', 'e.html'])
      expect(await back(name, { type: 'document', format: 'x' })).toBe('document-studio');
    expect(await back('a.md', { type: 'document', format: 'md' })).toBe('markdown-studio');
    for (const name of ['a.jpg', 'b.svg', 'c.psd', 'd.jfif']) expect(await back(name, { type: 'image' })).toBe('document');
    expect(asked.some((c) => c.do === 'openFile')).toBe(false);
  });
  it('leaves other kinds to the program of the computer', async () => {
    for (const name of ['answer.json', 'film.mp4', 'song.mp3', 'server.log']) {
      expect(await back(name)).toBe('home');
      expect(asked.map((c) => c.do)).toEqual(['openFile']);
    }
  });
  it('opens a kind here when the computer may not be asked to', async () => {
    answers.openFile = () => Promise.reject({ code: 'unsupportedFormat', what: 'opening this file from here' });
    expect(await back('old.wmv', { type: 'media', details: { videoTracks: 1 } })).toBe('convert-video');
    expect(store.notices).toHaveLength(0);
  });
});
