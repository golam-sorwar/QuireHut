import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { MarkdownAsk } from '@/bindings/MarkdownAsk';
import type { MarkdownOpened } from '@/bindings/MarkdownOpened';
import type { MdStep } from '@/bindings/MdStep';
import { Desk } from '@/lib/markdown/desk';
import { put } from '@/lib/markdown/text';

/** What the engine was asked, with the way to answer it. */
const asked: { ask: MarkdownAsk; answer: (r: unknown) => void; fail: () => void }[] = [];
vi.mock('@/lib/bridge', () => ({
  call: (_: string, { ask }: { ask: MarkdownAsk }) => new Promise((answer, fail) => asked.push({ ask, answer, fail })),
}));
vi.mock('@/lib/store', () => ({ report: vi.fn(), settings: {} }));

const state = { version: 1, guessed: false, undo: false, redo: false };
const desk = (text = '', saved = true) =>
  new Desk({
    session: 's',
    name: 'a.md',
    folder: null,
    saved,
    text,
    frame: { parts: [], headings: [], diagnostics: [], meta: [], state },
  } as unknown as MarkdownOpened);
const patch = {
  answer: { type: 'patch', data: [{ from: 0, gone: 0, by: 0, parts: [], pieces: [], redraw: [], meta: [], state }, null] },
  saved: false,
};
const saved = { state: 'saved', name: 'a.md', folder: null };
const steps = (n: number): MdStep[] => {
  const a = asked[n]!.ask;
  return a.act === 'wish' && a.wish.ask === 'steps' ? a.wish.steps : [];
};
const words = (n: number) => steps(n).map((s) => (s.step === 'change' ? s.change.edits[0]!.text : s.step));
const write = (d: Desk, s: string) => {
  for (const c of s) d.edit(put(d.lines.length, d.lines.length, c), 'typed');
};
const pass = (ms: number) => vi.advanceTimersByTimeAsync(ms);

describe('a document that is written while the engine works', () => {
  beforeEach(() => {
    asked.length = 0;
    vi.useFakeTimers();
  });
  it('keeps a received article unsaved until it has a file of its own', async () => {
    const text = '# 記事\n\nবাংলা 🌿';
    const d = desk(text, false);
    expect(d.saved.value).toBe(false);
    expect(d.lines.all()).toBe(text);
    expect(d.undoable.value).toBe(false);
    expect(asked).toHaveLength(0);
    const place = d.save();
    asked[0]!.answer({ state: 'place' });
    await place;
    expect(d.saved.value).toBe(false);
    const copy = d.saveAs('copy', true);
    asked[1]!.answer(saved);
    await copy;
    expect(d.saved.value).toBe(false);
    const own = d.saveAs('own');
    asked[2]!.answer(saved);
    await own;
    expect(d.saved.value).toBe(true);
  });
  it('never saves an earlier article after an edit and its repair fail', async () => {
    const d = desk('Draft', false);
    write(d, ' A');
    const attempt = d.saveAs('first').then(
      () => 'saved',
      () => 'refused',
    );
    await pass(1);
    asked[0]!.fail();
    await pass(1);
    asked[1]!.answer({ answer: { type: 'text', data: 'Draft' } });
    await pass(1);
    asked[2]!.fail();
    await pass(1);
    expect(asked.map((a) => a.ask.act)).not.toContain('saveAs');
    expect(await attempt).toBe('refused');
    expect(d.saved.value).toBe(false);
    expect(d.lines.all()).toBe('Draft A');

    const retry = d.saveAs('second');
    await pass(1);
    write(d, ' B');
    asked[3]!.answer({ answer: { type: 'text', data: 'Draft' } });
    await pass(1);
    expect(words(4)).toEqual(['Draft A B']);
    asked[4]!.answer(patch);
    await pass(1);
    asked[5]!.answer({ answer: { type: 'frame', data: { parts: [], headings: [], diagnostics: [], meta: [], state } } });
    await pass(1);
    expect(asked[6]!.ask.act).toBe('saveAs');
    asked[6]!.answer(saved);
    expect((await retry).state).toBe('saved');
    await pass(1);
    expect(asked).toHaveLength(7);
    expect(d.lines.all()).toBe('Draft A B');
    expect(d.saved.value).toBe(true);
  });
  it('marks Undo as unsaved before the engine answers', async () => {
    const d = desk('Draft');
    write(d, 'A');
    await pass(1);
    asked[0]!.answer(patch);
    await pass(1);
    const done = d.save();
    asked[1]!.answer(saved);
    await done;
    expect(d.saved.value).toBe(true);
    await d.undo();
    expect(d.lines.all()).toBe('Draft');
    expect(d.saved.value).toBe(false);
  });
  it('does not undo a newer Redo while waiting for recovered history', async () => {
    const d = desk('AB');
    const history = {
      ...patch,
      answer: { type: 'patch', data: [{ ...patch.answer.data[0], state: { ...state, undo: true } }, null] },
    };
    d.edit(put(0, 0, 'X'));
    await pass(1);
    asked[0]!.answer(history);
    await pass(1);
    await d.undo();
    await pass(1);
    const pending = d.undo();
    await d.redo();
    asked[1]!.answer(history);
    await pass(1);
    asked[2]!.answer(history);
    await pass(1);
    expect(asked).toHaveLength(3);
    await pending;
    expect(d.lines.all()).toBe('XAB');
    await d.undo();
    expect(d.lines.all()).toBe('AB');
  });
  it('waits for the displayed text if the reply to a recovered Undo is lost', async () => {
    const d = desk('Draft A');
    d.state.value = { ...d.state.value, undo: true };
    const undo = d.undo();
    await pass(1);
    expect(words(0)).toEqual(['undo']);
    const done = d.save();
    expect(asked).toHaveLength(1);
    asked[0]!.fail();
    await pass(1);
    asked[1]!.answer({ answer: { type: 'text', data: 'Draft' } });
    await pass(1);
    expect(words(2)).toEqual(['Draft A']);
    asked[2]!.answer(patch);
    await pass(1);
    asked[3]!.answer({
      answer: { type: 'frame', data: { parts: [], headings: [], diagnostics: [], meta: [], state } },
      saved: false,
    });
    await pass(1);
    expect(asked[4]!.ask.act).toBe('save');
    asked[4]!.answer(saved);
    await Promise.all([done, undo]);
    expect(d.lines.all()).toBe('Draft A');
    expect(d.saved.value).toBe(true);
  });
  it('is saved before letters that were written after the command', async () => {
    const d = desk();
    write(d, 'a');
    await pass(1);
    write(d, 'b');
    const done = d.save();
    write(d, 'c');
    asked[0]!.answer(patch);
    await pass(1);
    expect(words(1)).toEqual(['b', 'c']);
    write(d, 'd');
    asked[1]!.answer(patch);
    await pass(1);
    expect(asked[2]!.ask.act).toBe('save');
    expect(asked).toHaveLength(3);
    asked[2]!.answer(saved);
    expect((await done).state).toBe('saved');
    expect(d.saved.value).toBe(false);
    await pass(1);
    expect(words(3)).toEqual(['d']);
  });
  it('is saved at once when the engine has everything', async () => {
    const d = desk();
    void d.save();
    expect(asked[0]!.ask.act).toBe('save');
  });
  it('keeps ordinary typing in words through undo and redo even when the preview falls behind', async () => {
    const d = desk();
    write(d, '# Notes\n\n');
    await pass(500);
    write(d, 'Hello *there* world');
    asked[0]!.answer(patch);
    await pass(1);
    expect(steps(1).filter((s) => s.step === 'change' && !s.joined)).toHaveLength(3);
    await d.undo();
    expect(d.lines.all()).toBe('# Notes\n\nHello *there* ');
    await d.undo();
    expect(d.lines.all()).toBe('# Notes\n\nHello ');
    await d.redo();
    await d.redo();
    expect(d.lines.all()).toBe('# Notes\n\nHello *there* world');
  });
  it.each([
    ['many lines', '\n'.repeat(3000)],
    ['one long line', 'x'.repeat(200_001)],
  ])('makes one step of words that wait for a slow answer in a large document with %s', async (_, prefix) => {
    const d = desk(prefix),
      single = () => steps(asked.length - 1).filter((s) => s.step === 'change' && !s.joined).length;
    write(d, 'a');
    await pass(1);
    write(d, ' few quick words');
    asked[0]!.answer(patch);
    await pass(1);
    expect(single(), 'a quick answer keeps every word apart').toBe(3);
    await pass(500);
    write(d, ' more');
    write(d, ' and more of them');
    asked[1]!.answer(patch);
    await pass(1);
    expect(single(), 'all of it goes on with the last word').toBe(0);
    await d.undo();
    expect(d.lines.all()).toBe(prefix + 'a few quick ');
  });
});
