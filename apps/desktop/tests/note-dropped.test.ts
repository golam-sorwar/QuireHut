import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { effectScope, ref } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { useDropped as Dropped } from '@/notes/write/dropped';

const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<object>()), call }));
const { AppError } = await import('@/lib/bridge');
const { dropped } = await import('@/lib/store');
const { decodeLink } = await import('@/notes/links/place');
const { useDropped, usualWay } = await import('@/notes/write/dropped');
const file = (name: string, handle: string | null = name) => ({ name, handle, bytes: 1 }) as unknown as OpenedFile;
afterEach(() => {
  call.mockReset();
  localStorage.clear();
});

it('puts pictures into the text, links other files and names what it could not use', async () => {
  const visible = ref(false),
    put = vi.fn(),
    link = vi.fn<(raw: string) => boolean>(() => true),
    said = vi.fn(),
    scope = effectScope();
  let done: Promise<void> | undefined;
  usualWay().value = 'attach';
  scope.run(() =>
    useDropped(visible, { open: () => true, run: (act) => (done = act()), put, block: put, link, said, apart: vi.fn() }),
  );
  expect(dropped.value).toBe(null);
  visible.value = true;
  await Promise.resolve();
  call.mockImplementation(async (name: string, args: { ask?: { handle: string }; handle?: string }) => {
    if (name === 'notebook' && args.ask!.handle.startsWith('bad')) throw new Error('no');
    return name === 'notebook' ? 'assets/a.png' : name === 'linkFile' ? 'id' : null;
  });
  dropped.value!([file('a [x](y).PNG'), file('bad.jpg'), file('table.csv'), file('gone.txt', null)]);
  await done;
  expect(put.mock.calls).toEqual([['![a x (y)](assets/a.png)']]);
  expect(JSON.parse(link.mock.calls[0]![0])).toMatchObject({ version: 1, id: 'id', name: 'table.csv' });
  expect(link).toHaveBeenCalledTimes(1);
  expect(said.mock.calls[0]![0]).toMatch(/^Not added: bad\.jpg, gone\.txt\. /);
  expect(call).toHaveBeenCalledWith('forget', { handles: ['a [x](y).PNG', 'bad.jpg', 'table.csv'] });
  visible.value = false;
  await Promise.resolve();
  expect(dropped.value).toBe(null);
  scope.stop();
});

describe('a file with words', () => {
  const put = vi.fn(),
    block = vi.fn(),
    link = vi.fn<(raw: string) => boolean>(() => true),
    said = vi.fn(),
    apart = vi.fn(async () => {});
  let scope: ReturnType<typeof effectScope>, done: Promise<void> | undefined, files: ReturnType<typeof Dropped>;
  beforeEach(() => {
    for (const f of [put, block, link, said, apart]) f.mockClear();
    done = undefined;
    scope = effectScope();
    files = scope.run(() =>
      useDropped(ref(true), { open: () => true, run: (act) => (done = act()), put, block, link, said, apart }),
    )!;
    call.mockImplementation(async (name: string, args: { ask?: { act: string } }) =>
      name === 'linkFile'
        ? 'id'
        : args.ask?.act === 'contents'
          ? { text: '# Plan\n\n| A |\n| --- |\n\n', leftOut: ['1 chart'] }
          : null,
    );
  });
  afterEach(() => scope.stop());

  it('copies a file into the notebook when asked, without keeping a link to the original', async () => {
    call.mockImplementation(async (_: string, args: { ask?: { act: string } }) =>
      args.ask?.act === 'keepAttachment' ? 'attachments/Plan.docx' : null,
    );
    dropped.value!([file('Plan.docx')]);
    files.pick('copy', false);
    await done;
    const place = decodeLink(link.mock.calls[0]![0])!;
    expect(place).toMatchObject({ name: 'Plan.docx', copy: 'attachments/Plan.docx' });
    expect(call).not.toHaveBeenCalledWith('linkFile', expect.anything());
    expect(said).not.toHaveBeenCalled();
    for (const copy of ['attachments/../a.txt', 'attachments/.a', 'attachments/a/b', '/etc/hosts', 'attachments/a\\b'])
      expect(decodeLink(JSON.stringify({ version: 1, ...place, copy }))).toBeUndefined();
  });

  it('waits for an answer, puts its content in and says what is missing', async () => {
    dropped.value!([file('Plan.docx')]);
    expect(done).toBeUndefined();
    expect(files.asking.value).toHaveLength(1);
    files.pick('content', true);
    await done;
    expect(block.mock.calls).toEqual([['# Plan\n\n| A |\n| --- |']]);
    expect(said).toHaveBeenCalledWith('Left out: 1 chart');
    expect(files.asking.value).toBeUndefined();
    // The answer holds for the next file too, until someone changes it in Settings.
    dropped.value!([file('Other.xlsx')]);
    await done;
    expect(block).toHaveBeenCalledTimes(2);
    expect(files.asking.value).toBeUndefined();
  });
  it('names a file once with the reason why its content is missing', async () => {
    call.mockRejectedValueOnce(
      new AppError({ code: 'invalidRequest', detail: 'Broken.docx: This file is damaged or is not a real DOCX file.' }),
    );
    dropped.value!([file('Broken.docx')]);
    files.pick('content', false);
    await done;
    expect(said.mock.calls).toEqual([['Not added: Broken.docx (This file is damaged or is not a real DOCX file).']]);
  });
  it('makes a note of each, and a PDF beside them becomes a card at once', async () => {
    dropped.value!([file('a.txt'), file('b.docx'), file('c.pdf')]);
    await done;
    expect(link).toHaveBeenCalledTimes(1);
    expect(files.asking.value!.map((f) => f.name)).toEqual(['a.txt', 'b.docx']);
    files.pick('notes', false);
    await done;
    expect(apart).toHaveBeenCalledWith(['a.txt', 'b.docx']);
    expect(usualWay().value).toBe('ask');
  });
  it('lets the files go when the question is closed', () => {
    dropped.value!([file('a.txt')]);
    files.dismiss();
    expect(call).toHaveBeenCalledWith('forget', { handles: ['a.txt'] });
    expect(done).toBeUndefined();
  });
});

describe('a note that takes one thing at a time', () => {
  const put = vi.fn(),
    link = vi.fn<(raw: string) => boolean>(() => true),
    said = vi.fn();
  let scope: ReturnType<typeof effectScope>, files: ReturnType<typeof Dropped>, busy: boolean, kept: () => void;
  // As the Notes view does it: what comes while something else runs is not begun.
  const run = async (act: () => Promise<void>) => {
    if (busy) return;
    busy = true;
    await act().finally(() => (busy = false));
  };
  const settled = async () => {
    for (let i = 0; i < 20; i++) await Promise.resolve();
  };
  beforeEach(() => {
    for (const f of [put, link, said]) f.mockClear();
    busy = false;
    scope = effectScope();
    files = scope.run(() => useDropped(ref(true), { open: () => true, run, put, block: put, link, said, apart: vi.fn() }))!;
    call.mockImplementation((name: string) =>
      name === 'notebook'
        ? new Promise((done) => (kept = () => done('assets/a.png')))
        : Promise.resolve(name === 'linkFile' ? 'id' : null),
    );
  });
  afterEach(() => scope.stop());

  it('keeps an answer that comes while the pictures of the same drop are still added', async () => {
    dropped.value!([file('Bed.png'), file('Seeds.csv')]);
    expect(files.asking.value).toHaveLength(1);
    files.pick('attach', false);
    await settled();
    expect(link).not.toHaveBeenCalled();
    kept();
    await settled();
    expect(put.mock.calls).toEqual([['![Bed](assets/a.png)']]);
    expect(JSON.parse(link.mock.calls[0]![0])).toMatchObject({ id: 'id', name: 'Seeds.csv' });
    expect(said).not.toHaveBeenCalled();
  });
  it('says so when the note could not take the files, and gives them back', async () => {
    busy = true;
    usualWay().value = 'attach';
    dropped.value!([file('Seeds.csv'), file('Plan.pdf')]);
    await settled();
    expect(link).not.toHaveBeenCalled();
    expect(said.mock.calls).toEqual([['Not added: Seeds.csv, Plan.pdf. The note was not ready. Add again.']]);
    expect(call).toHaveBeenCalledWith('forget', { handles: ['Seeds.csv', 'Plan.pdf'] });
  });
});
