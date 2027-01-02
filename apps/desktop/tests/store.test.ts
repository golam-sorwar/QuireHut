import { mount } from '@vue/test-utils';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { JobSnapshot } from '@/bindings/JobSnapshot';
import type { OpenedFile } from '@/bindings/OpenedFile';

const bridge = vi.hoisted(() => ({
  reply: {} as Record<string, (a: never) => unknown>,
  emit: (_: unknown) => {},
  close: () => {},
  studio: (_: { title: string; markdown: string; transfer?: { id: string; revision: number } }) => {},
  windowDo: vi.fn(async (_name: string) => {}),
}));
vi.mock('@/lib/bridge', async (real) => ({
  ...(await real<typeof import('@/lib/bridge')>()),
  call: (name: string, args: never) => Promise.resolve(bridge.reply[name]?.(args) ?? null),
  windowDo: bridge.windowDo,
  windowStays: () => Promise.resolve(true),
  listen: (f: (e: unknown) => void, close: () => void) => {
    bridge.emit = f;
    bridge.close = close;
    return Promise.resolve();
  },
  listenStudioHandoff: (f: typeof bridge.studio) => {
    bridge.studio = f;
    return Promise.resolve();
  },
}));
import NumberInput from '@/components/NumberInput.vue';
import * as store from '@/lib/store';
import { problems } from '@/lib/tools';

const doc = (id: string, dirty: boolean) =>
  ({ id, kind: 'document', title: id, session: { session: id, dirty }, file: {}, mode: '' }) as unknown as store.Tab;
const tick = () => new Promise((r) => setTimeout(r));

beforeEach(() => {
  store.tabs.splice(1);
  store.activeId.value = 'home';
  store.closing.value = null;
  store.leaving.value = null;
  store.offerCurrent.value = false;
  store.reviewedTables.clear();
  bridge.windowDo.mockClear();
  bridge.reply = { unsaved: () => [] };
});
describe('tabs', () => {
  it('reopens pictures from history in the editor even with an uncommon extension', async () => {
    for (const name of ['logo.SVG', 'image.psd', 'photo.jfif']) {
      bridge.reply.open = () => ({ session: name, warnings: [] });
      const file = { handle: name, name, info: { type: 'image' } } as OpenedFile;
      await store.reopen({ name, file, id: name, folder: '', at: 1, what: 'opened' });
      expect(store.activeId.value).toBe('doc-' + name);
    }
  });
  it('sends a video with unknown dimensions to the video tool alongside other file types', async () => {
    const files = [
      { handle: 'video', name: 'movie.flv', info: { type: 'media', details: { videoTracks: 1, width: 0, audioTracks: 1 } } },
      { handle: 'audio', name: 'audio.mka', info: { type: 'media', details: { videoTracks: 0, width: 0, audioTracks: 1 } } },
      { handle: 'text', name: 'readme.MD', info: { type: 'document', format: 'md' } },
      { handle: 'office', name: 'sheet.xlsx', info: { type: 'document', format: 'xlsx' } },
    ] as OpenedFile[];
    await store.openFiles(files);
    const opened = store.tabs.flatMap((t) => (t.kind === 'tool' ? t.files.map((file) => [t.tool, file.handle]) : []));
    expect(opened).toEqual([
      ['convert-video', 'video'],
      ['convert-audio', 'audio'],
      ['markdown-studio', 'text'],
      ['data-studio', 'office'],
    ]);
  });
  it('opens CSV, TSV and workbooks individually, reuses their open handles, and keeps direct conversion', async () => {
    const files = ['orders.CSV', 'figures.tsv', 'book.XLSX'].map((name) => ({ name, handle: name, info: null }) as OpenedFile);
    await store.openFiles(files);
    expect(store.tabs.slice(1)).toMatchObject(
      files.map((f) => ({ kind: 'tool', title: f.name, tool: 'data-studio', files: [f] })),
    );
    const file = files[1]!;
    await store.reopen({ file, id: 'h', name: file.name, folder: '', at: 1, what: 'opened' });
    expect(store.tabs).toHaveLength(4);
    expect(store.activeId.value).toBe(store.tabs[2]!.id);
    store.openTool('sheets-to-pdf', [files[2]!]);
    expect(store.tabs.at(-1)).toMatchObject({ kind: 'tool', tool: 'sheets-to-pdf', files: [files[2]] });
  });
  it('suggests the next action when several files of one kind are opened in order', async () => {
    store.notices.splice(0);
    store.settings.suggestOpenActions = true;

    let n = 0;
    bridge.reply.open = ({ handle }: { handle: string }) => ({
      session: `s${++n}`,
      warnings: [],
      info: { type: ['i1', 'i2', 'i3', 'm2'].includes(String(handle)) ? 'image' : 'pdf' },
    });

    const pdfs = [
      { handle: 'p1', name: 'a.pdf', info: { type: 'pdf' } },
      { handle: 'p2', name: 'b.pdf', info: { type: 'pdf' } },
    ] as OpenedFile[];
    await store.openFiles(pdfs);
    const note = store.notices.at(-1)!;
    expect(note.title).toBe('2 PDFs opened.');
    expect(note.action?.label).toBe('Merge them');
    note.action?.run();
    const merge = store.tabs.find((t) => t.kind === 'tool' && t.tool === 'merge');
    expect(merge && merge.kind === 'tool' ? merge.files.map((f) => f.name) : []).toEqual(['a.pdf', 'b.pdf']);

    store.notices.splice(0);
    await store.openFiles([
      { handle: 'i1', name: 'one.png', info: { type: 'image' } },
      { handle: 'i2', name: 'two.jpg', info: { type: 'image' } },
      { handle: 'i3', name: 'three.png', info: { type: 'image' } },
    ] as OpenedFile[]);
    expect(store.notices.at(-1)).toMatchObject({ title: '3 photos opened.', action: { label: 'Same change for all' } });

    store.notices.splice(0);
    await store.openFiles([
      { handle: 'v1', name: 'a.mp4', info: { type: 'media', details: { videoTracks: 1 } } },
      { handle: 'v2', name: 'b.mp4', info: { type: 'media', details: { videoTracks: 1 } } },
    ] as OpenedFile[]);
    const videoNote = store.notices.at(-1)!;
    expect(videoNote).toMatchObject({ title: '2 videos opened.', action: { label: 'Join them' } });
    videoNote.action?.run();
    const join = store.tabs.find((t) => t.kind === 'tool' && t.tool === 'merge-video');
    expect(join && join.kind === 'tool' ? join.files.map((f) => f.name) : []).toEqual(['a.mp4', 'b.mp4']);

    store.notices.splice(0);
    await store.openFiles([
      { handle: 'm1', name: 'a.pdf', info: { type: 'pdf' } },
      { handle: 'm2', name: 'b.png', info: { type: 'image' } },
    ] as OpenedFile[]);
    expect(store.notices.some((x) => x.title.includes('opened.'))).toBe(false);

    store.notices.splice(0);
    bridge.reply.inspect = ({ handle }: { handle: string }) => ({ handle, name: handle, error: { code: 'passwordRequired' } });
    const opening = store.openFiles([
      { handle: 'p3', name: 'c.pdf', info: { type: 'pdf' } },
      { handle: 'locked', name: 'secret.pdf' } as OpenedFile,
    ] as OpenedFile[]);
    await tick();
    store.locked.value?.done(null);
    await opening;
    expect(store.notices.some((x) => /opened\./.test(x.title))).toBe(false);
  });
  it('does not suggest open actions when the setting is off', async () => {
    store.notices.splice(0);
    store.settings.suggestOpenActions = false;
    bridge.reply.open = () => ({ session: 'off1', warnings: [] });
    await store.openFiles([
      { handle: 'o1', name: 'a.pdf', info: { type: 'pdf' } },
      { handle: 'o2', name: 'b.pdf', info: { type: 'pdf' } },
    ] as OpenedFile[]);
    expect(store.notices.some((x) => x.title.includes('opened.'))).toBe(false);
    store.settings.suggestOpenActions = true;
  });
  it('keeps a document sent while a close question is waiting', async () => {
    await store.start();
    store.closing.value = doc('pending', true);
    bridge.emit({ type: 'opened', data: [{ handle: 'note', name: 'note.md', info: { type: 'document', format: 'md' } }] });
    await tick();
    expect(store.tabs).toHaveLength(1);
    store.closing.value = null;
    await tick();
    expect(store.tabs[1]?.title).toBe('note.md');
  });
  it('keeps an article from Browser while a close question is waiting', async () => {
    await store.start();
    const made: unknown[] = [];
    bridge.reply.markdown = ({ ask }: { ask: { name: string; text: string } }) => {
      made.push(ask);
      return { session: 'article', name: ask.name, text: ask.text, saved: false };
    };
    store.closing.value = doc('pending', true);
    bridge.studio({ title: '記事.md', markdown: '# 記事' });
    await tick();
    expect(store.tabs).toHaveLength(1);
    expect(made).toEqual([{ act: 'new', name: '記事.md', text: '# 記事', received: true }]);
    store.closing.value = null;
    await tick();
    expect(store.tabs[1]).toMatchObject({ tool: 'markdown-studio', title: '記事.md' });
    expect(store.written.get(store.tabs[1]!.id)).toMatchObject({ text: '# 記事', saved: false });
    expect(made).toHaveLength(1);
    const id = store.tabs[1]!.id;
    store.written.delete(id); // The mounted editor has taken ownership.
    store.activeId.value = 'home';
    bridge.studio({ title: '記事.md', markdown: '# 記事' });
    await tick();
    expect(store.tabs).toHaveLength(2);
    expect(store.activeId.value).toBe(id);
    expect(store.written.has(id)).toBe(false);
    store.closeTab(id);
    expect(store.closing.value).toMatchObject({ id });
    bridge.studio({ title: '記事.md', markdown: '# 記事' });
    await tick();
    store.closeTab(id, true);
    store.closing.value = null;
    await tick();
    expect(store.tabs).toHaveLength(1);
    expect(store.written.has(id)).toBe(false);
  });
  it('stops offering a draft recovered by a Browser retry but keeps other recovery choices', async () => {
    const article = { id: 'old/article', name: 'Draft.md', changes: 1, when: 1 };
    const other = { ...article, id: 'old/other' };
    bridge.reply.unsaved = () => [article, other];
    await store.start();
    const transfer = { id: 'a'.repeat(32), revision: 1 };
    bridge.reply.markdown = () => {
      bridge.reply.unsaved = () => [other];
      return { session: 'retry', name: article.name, text: 'Recovered', saved: false, receipt: { ...transfer, durable: true } };
    };
    bridge.studio({ title: article.name, markdown: 'Original', transfer });
    await tick();
    expect(store.written.get(store.activeId.value)?.text).toBe('Recovered');
    expect(store.leftovers.value).toEqual([other]);
    store.closeTab(store.activeId.value, true);
  });
  it('requires a fresh close question for work recovered after the first question', async () => {
    const draft = { id: 'old/document', name: 'Recovered.pdf', changes: 2, when: 1 };
    bridge.reply.unsaved = () => [draft];
    bridge.reply.recover = () => ({ file: { name: draft.name }, session: { session: 'restored', dirty: true, warnings: [] } });
    await store.start();
    store.tabs.push(doc('first', true));
    bridge.close();
    expect(store.leaving.value?.unsaved).toEqual(['first']);
    await store.recover(draft);
    bridge.close();
    await store.confirmLeave();
    expect(bridge.windowDo).not.toHaveBeenCalledWith('leave');
    expect(store.leaving.value).toBeNull();
    bridge.close();
    expect(store.leaving.value?.unsaved).toEqual(['first', draft.name]);
    await store.confirmLeave();
    expect(bridge.windowDo).toHaveBeenCalledWith('leave');
  });
  it('stays open while recovery is pending, even when no tab is dirty yet', async () => {
    const draft = { id: 'old/document', name: 'Recovered.pdf', changes: 2, when: 1 };
    bridge.reply.unsaved = () => [draft];
    bridge.reply.recover = () => ({ file: { name: draft.name }, session: { session: 'restored', dirty: true, warnings: [] } });
    await store.start();
    const recovering = store.recover(draft);
    bridge.close();
    await recovering;
    expect(bridge.windowDo).not.toHaveBeenCalledWith('leave');
    bridge.close();
    expect(store.leaving.value?.unsaved).toEqual([draft.name]);
  });
  it.each(['inspect', 'open'])('keeps a recovered scan available for retry when %s fails', async (step) => {
    const scan = { id: 'older/one', name: 'Scanned page 001.png', changes: 0, when: 1 };
    const media = { handle: 'scan', revision: 'r', name: scan.name, bytes: 100, info: null, error: null };
    const info = { type: 'image', format: 'png' };
    const error = { code: 'workerCrashed' };
    const forget = vi.fn();
    let retry = false;
    bridge.reply.unsaved = () => [scan];
    bridge.reply.recover = () => ({ media });
    bridge.reply.forget = forget;
    bridge.reply.inspect = () => (!retry && step === 'inspect' ? { ...media, error } : { ...media, info });
    bridge.reply.open = () => {
      if (!retry && step === 'open') throw error;
      return { session: 'restored', dirty: false, info, warnings: [] };
    };
    await store.start();
    await store.recover(scan);
    expect(store.leftovers.value).toEqual([scan]);
    expect(store.tabs).toHaveLength(1);
    expect(forget).toHaveBeenCalledWith({ handles: [media.handle] });
    retry = true;
    await store.recover(scan);
    expect(store.leftovers.value).toEqual([]);
    expect(store.active.value).toMatchObject({ title: scan.name, session: { dirty: true } });
    bridge.close();
    expect(store.leaving.value?.unsaved).toEqual([scan.name]);
  });
  it('asks before quitting or closing a recovered scan even without any edits', async () => {
    const scan = { id: 'older/one', name: 'Scanned page 001.png', changes: 0, when: 1 };
    const media = { handle: 'scan', revision: 'r', name: scan.name, bytes: 100, info: null, error: null };
    const info = { type: 'image', format: 'png' };
    bridge.reply.unsaved = () => [scan];
    bridge.reply.recover = () => ({ media });
    bridge.reply.inspect = () => ({ ...media, info });
    bridge.reply.open = ({ handle }: { handle: string }) => ({ session: handle, dirty: false, info, warnings: [] });
    await store.start();
    await store.recover(scan);
    expect(store.leftovers.value).toEqual([]);
    expect(store.active.value).toMatchObject({ id: 'doc-scan', title: scan.name });
    bridge.close();
    expect(bridge.windowDo).not.toHaveBeenCalledWith('leave');
    expect(store.leaving.value?.unsaved).toEqual([scan.name]);
    store.leaving.value = null;
    store.closeTab('doc-scan');
    expect(store.closing.value?.id).toBe('doc-scan');
    store.closeTab('doc-scan', true);
    store.closing.value = null;
    await store.openFiles([{ ...media, handle: 'on-disk', info } as OpenedFile]);
    expect(store.hasUnsaved(store.active.value)).toBe(false);
    bridge.close();
    expect(bridge.windowDo).toHaveBeenCalledWith('leave');
  });
  it('refuses a stale answer if an unsaved document changes without changing its name', async () => {
    await store.start();
    store.tabs.push(doc('first', true));
    bridge.close();
    store.documents.value[0]!.session.version = 2;
    await store.confirmLeave();
    expect(bridge.windowDo).not.toHaveBeenCalledWith('leave');
  });
  it('does not stop a different job just because the number of jobs stayed the same', async () => {
    await store.start();
    store.jobs.set('first', { job: 'first', state: 'running', items: [] });
    bridge.close();
    store.jobs.delete('first');
    store.jobs.set('second', { job: 'second', state: 'running', items: [] });
    await store.confirmLeave();
    store.jobs.delete('second');
    expect(bridge.windowDo).not.toHaveBeenCalledWith('leave');
  });
  it('does not discard more typing in an already unsaved tool while asking to close', async () => {
    await store.start();
    store.tabs.push({ id: 'form', kind: 'tool', title: 'Form', tool: 'build-form', files: [] });
    store.unsaved.set('form', () => true);
    bridge.close();
    document.dispatchEvent(new Event('input'));
    await store.confirmLeave();
    store.closeTab('form', true);
    expect(bridge.windowDo).not.toHaveBeenCalledWith('leave');
  });
  it('stays open if Browser sends text while the close question is waiting', async () => {
    await store.start();
    store.tabs.push(doc('first', true));
    bridge.close();
    bridge.reply.markdown = () => ({ session: 'sent', name: 'Draft.md', text: 'New', saved: false });
    bridge.studio({ title: 'Draft.md', markdown: 'New' });
    await store.confirmLeave();
    await tick();
    expect(bridge.windowDo).not.toHaveBeenCalledWith('leave');
    expect(store.active.value.title).toBe('Draft.md');
    store.closeTab(store.activeId.value, true);
  });
  it('withdraws consent if a file starts opening during the Browser question', async () => {
    await store.start();
    store.tabs.push(doc('first', true));
    const page = window as Window & { quireHutLeaveReady?: () => boolean };
    let ready: boolean | undefined;
    bridge.windowDo.mockImplementationOnce(async () => {
      const opening = store.openFiles([
        { handle: 'text', name: 'note.md', info: { type: 'document', format: 'md' } } as OpenedFile,
      ]);
      ready = page.quireHutLeaveReady?.();
      await opening;
    });
    bridge.close();
    await store.confirmLeave();
    expect(ready).toBe(false);
  });
  it('withdraws quit consent when an already unsaved page changes during the Browser question', async () => {
    await store.start();
    store.tabs.push(doc('pending', true));
    const page = window as Window & { quireHutLeaveReady?: () => boolean };
    const replies: (boolean | undefined)[] = [];
    bridge.windowDo.mockImplementationOnce(async () => {
      document.dispatchEvent(new Event('input'));
      replies.push(page.quireHutLeaveReady?.());
    });
    bridge.close();
    await store.confirmLeave();
    expect(replies).toEqual([false]);
    expect(page.quireHutLeaveReady).toBeUndefined();
    bridge.windowDo.mockImplementationOnce(async () => {
      replies.push(page.quireHutLeaveReady?.());
    });
    bridge.close();
    await store.confirmLeave();
    expect(replies).toEqual([false, true]);
  });
  it('waits for the window close question before asking for a password after inspection', async () => {
    const file = { handle: 'locked', name: 'locked.pdf' } as OpenedFile;
    bridge.reply.inspect = () => ({ ...file, error: { code: 'passwordRequired' } });
    const opening = store.openFiles([file]);
    store.leaving.value = { unsaved: ['note.md'], working: false, snapshot: '' };
    await tick();
    const early = store.locked.value;
    store.leaving.value = null;
    await tick();
    const prompt = store.locked.value;
    prompt?.done(null);
    await opening;
    expect(early).toBeNull();
    expect(prompt?.file.name).toBe(file.name);
  });
  it('keeps focus on a close question that appears while an image is opening', async () => {
    const file = { handle: 'img', name: 'picture.png', info: { type: 'image' } } as OpenedFile;
    bridge.reply.open = () => {
      store.closing.value = doc('pending', true);
      return { session: 'img', warnings: [] };
    };
    const opening = store.openFiles([file]);
    await tick();
    const before = store.activeId.value;
    store.closing.value = null;
    await opening;
    expect(before).toBe('home');
    expect(store.activeId.value).toBe('doc-img');
  });
  it('only a drop sends a file to the active tool', async () => {
    await store.start();
    const data = [{ handle: 'image', name: 'valley.png', info: { type: 'image' } }];
    const receive = vi.fn();
    store.dropped.value = receive;
    bridge.reply.open = () => ({ session: 'image', warnings: [] });
    try {
      bridge.emit({ type: 'opened', data });
      await tick();
      expect(receive).not.toHaveBeenCalled();
      expect(store.activeId.value).toBe('doc-image');
      bridge.emit({ type: 'dropped', data });
      expect(receive).toHaveBeenCalledWith(data);
    } finally {
      store.dropped.value = null;
    }
  });
  it('closing twice quickly never reaches the next tab', () => {
    store.tabs.push(doc('a', false), doc('b', true));
    store.closeTab('a');
    store.closeTab('a');
    expect(store.tabs.map((t) => t.id)).toEqual(['home', 'b']);
    store.closeTab('b');
    expect(store.closing.value?.id).toBe('b');
  });
  it('asks before dropping an unsaved result or typed form entry', () => {
    store.tabs.push({ id: 't', kind: 'tool', title: 'Merge', tool: 'merge', files: [] });
    let pending = true;
    store.unsaved.set('t', () => pending);
    store.closeTab('t');
    expect(store.tabs).toHaveLength(2);
    pending = false;
    store.closeTab('t');
    expect(store.tabs).toHaveLength(1);
  });
});
describe('jobs', () => {
  it('notices a job that ends while its first snapshot is on the way', async () => {
    await store.start();
    const item = { state: 'completed', outputs: [] };
    let first = true;
    bridge.reply.snapshot = () => {
      if (!first) return { job: 'j', state: 'completed', items: [item] };
      first = false;
      bridge.emit({ type: 'job', data: { job: 'j', index: 0, item, state: 'completed', sequence: 1 } });
      return { job: 'j', state: 'running', items: [{ state: 'running', outputs: [] }] };
    };
    const s: JobSnapshot | string = await Promise.race([
      store.finished('j'),
      new Promise<string>((r) => setTimeout(() => r('never ended'), 200)),
    ]);
    expect(s).toMatchObject({ state: 'completed' });
  });
});
describe('opening a tool on a document that is already open', () => {
  const file = { handle: 'disk', revision: 'old', name: 'a.pdf', bytes: 10, info: { type: 'pdf' }, error: null };
  function live() {
    store.tabs.push({
      id: 'doc-1',
      kind: 'document',
      title: 'a.pdf',
      mode: 'view',
      file,
      session: { session: 'live', bytes: 24, info: { type: 'pdf' }, dirty: true, version: 3 },
    } as unknown as store.Tab);
    store.activeId.value = 'doc-1';
  }
  it('gives the form the edited session, and the same handle when the file is chosen again', () => {
    live();
    store.openTool('rotate-pdf');
    const doc = store.documents.value[0]!;
    expect(doc.task).toMatchObject({ tool: 'rotate-pdf', files: [{ handle: 'live', bytes: 24, revision: '' }] });
    store.openTool('crop-pdf', [file as unknown as OpenedFile]);
    expect(doc.task).toMatchObject({ tool: 'crop-pdf', files: [{ handle: 'live' }] });
    expect(store.active.value).toBe(doc);
  });
  it('keeps explicit search pages and the active draft while switching PDF tasks', () => {
    live();
    const doc = store.documents.value[0]!;
    store.handovers.set(doc.id, { unfinished: () => false, ready: async () => true, scope: () => ({ page: 4, chosen: [4, 0] }) });
    try {
      store.openTool('split');
      expect(doc.task).toMatchObject({ tool: 'split', values: { by: 'ranges', ranges: '1; 5' } });
      store.openSearched('save just page 2', 'extract');
      expect(doc.task).toMatchObject({ tool: 'extract', values: { pages: '2' }, files: [{ handle: 'live' }] });
      store.openSearched('compress PDF under 500 KB', 'compress-pdf');
      expect(doc.task).toMatchObject({ tool: 'compress-pdf', values: { preset: 'target', limit: 499999 } });
      expect(doc.task?.values.pages).toBeUndefined();
      expect(store.active.value).toBe(doc);
    } finally {
      store.handovers.delete(doc.id);
    }
  });
  it('keeps an active PDF job when the person declines to leave the task', () => {
    live();
    const doc = store.documents.value[0]!;
    store.openTool('merge');
    const task = doc.task!;
    task.guard = vi.fn();
    task.busy = () => true;
    store.openTool('split');
    expect(task.guard).toHaveBeenCalledOnce();
    expect(doc.task).toBe(task);
    expect(store.isRunning(doc)).toBe(true);
  });
  it('does not open another tool while a close question is waiting', () => {
    live();
    store.closing.value = store.tabs[1] ?? null;
    const before = store.tabs.length;
    store.openTool('edit-pdf');
    expect(store.tabs).toHaveLength(before);
    expect(store.activeId.value).toBe('doc-1');
  });
  it('focuses the open document instead of reading the disk file again', async () => {
    live();
    let opened = false;
    bridge.reply.open = () => {
      opened = true;
      return { session: 'other', warnings: [] };
    };
    store.modeSetters.set('doc-1', () => Promise.resolve(false));
    await store.openFiles([file as unknown as OpenedFile], 'form');
    expect(opened).toBe(false);
    expect(store.tabs.filter((t) => t.kind === 'document')).toHaveLength(1);
    const tab = store.tabs.find((t) => t.id === 'doc-1');
    expect(tab?.kind === 'document' ? tab.mode : '').toBe('view');
    store.modeSetters.delete('doc-1');
  });
  it('opens the disk file when that is asked for', async () => {
    live();
    bridge.reply.open = () => ({ session: 'disk', warnings: [], bytes: 10, info: { type: 'pdf' }, dirty: false, version: 1 });
    await store.openFiles([file as unknown as OpenedFile], '', true);
    expect(store.tabs.filter((t) => t.kind === 'document').map((t) => t.id)).toEqual(['doc-1', 'doc-disk']);
  });
  it('opens reviewed cells in a new Data Studio tab', () => {
    store.openReviewedTable({ sheetName: 'Prices', sourceName: 'a.pdf' } as never);
    const tab = store.tabs.at(-1);
    expect(tab).toMatchObject({ kind: 'tool', tool: 'data-studio', title: 'Prices' });
    expect(tab && store.reviewedTables.get(tab.id)).toMatchObject({ sourceName: 'a.pdf' });
  });
});
describe('passwords', () => {
  it('asks for one file at a time', async () => {
    bridge.reply.inspect = ({ handle }: { handle: string }) => ({ handle, name: handle, error: { code: 'passwordRequired' } });
    const file = (handle: string) => ({ handle, name: handle, info: null }) as unknown as OpenedFile;
    const both = Promise.all([store.identify(file('one')), store.identify(file('two'))]);
    await tick();
    for (const name of ['one', 'two']) {
      expect(store.locked.value?.file.name).toBe(name);
      store.locked.value!.done({ ...file(name), info: { type: 'pdf' } } as unknown as OpenedFile);
      await tick();
    }
    expect((await both).every((f) => f.info)).toBe(true);
    expect(store.locked.value).toBeNull();
  });
});
describe('numbers', () => {
  it('leaves typed text alone while its owner rounds the value', async () => {
    // Like a size in per cent: 1234 pixels wide, kept as whole pixels.
    const w = mount(NumberInput, {
      props: {
        modelValue: 100,
        'onUpdate:modelValue': (v: number | null) =>
          w.setProps({ modelValue: Math.round((Math.round(((v ?? 0) / 100) * 1234) / 1234) * 1e4) / 100 }),
      },
    });
    const i = w.get('input');
    for (const t of ['5', '50', '50.', '50.5']) {
      await i.setValue(t);
      expect((i.element as HTMLInputElement).value).toBe(t);
    }
    await i.trigger('blur');
    expect((i.element as HTMLInputElement).value).toBe('50.49');
  });
  it('refuses fractions where only whole numbers make sense', () => {
    const f = { key: 'n', label: 'Pages', type: 'number', value: 1, min: 1 } as const;
    expect(problems([f], { n: 1.5 })).toEqual({ n: 'Use a whole number' });
    expect(problems([{ ...f, decimal: true }], { n: 1.5 })).toEqual({});
  });
});
