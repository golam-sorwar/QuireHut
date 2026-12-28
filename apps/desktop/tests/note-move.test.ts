import { describe, expect, it } from 'vitest';
import { Lines } from '@/lib/markdown/text';
import { blockAt, moveTo, step } from '@/notes/write/move';
import { noteText } from '@/notes/write/shapes';

const of = (s: string) => noteText(new Lines(s), '\n');
/** Moves the block of a line before another line. */
function go(s: string, line: number, before: number): string {
  const t = of(s),
    r = moveTo(t, blockAt(t, line)!, before);
  if (r) t.l.apply(r.change.edits);
  return t.l.all();
}
function random(seed: number) {
  let n = seed;
  return () => {
    n = (n * 1664525 + 1013904223) >>> 0;
    return n / 2 ** 32;
  };
}
describe('moving lines in a note', () => {
  it('takes a paragraph with the empty line beside it', () => {
    expect(go('a\n\nb\n\nc', 0, 3)).toBe('b\n\na\n\nc');
    expect(go('a\n\nb\n\nc', 0, 5)).toBe('b\n\nc\n\na');
    expect(go('a\n\nb\n\nc', 4, 0)).toBe('c\n\na\n\nb');
    expect(go('a\n\nb\n\nc\n', 0, 6)).toBe('b\n\nc\n\na\n');
  });
  it('takes an item with everything inside of it and counts anew', () => {
    expect(go('- a\n  - x\n- b\n- c', 0, 3)).toBe('- b\n- a\n  - x\n- c');
    expect(go('- a\n  - x\n- b', 2, 1)).toBe('- a\n  - x\n- b');
    expect(go('- a\n  - x\n- b', 2, 0)).toBe('- b\n- a\n  - x');
    expect(go('1. a\n2. b\n3. c', 2, 0)).toBe('1. c\n2. a\n3. b');
  });
  it('keeps a table and code in one piece and apart from words', () => {
    const table = '| a |\n| - |\n| b |';
    expect(go(`one\n\n${table}\n\ntwo\nthree`, 3, 0)).toBe(`${table}\n\none\n\ntwo\nthree`);
    expect(go(`one\n\n${table}\n\ntwo`, 0, 3)).toBe(`${table}\n\none\n\ntwo`);
    expect(go('- a\n- b\n\nwords', 3, 1)).toBe('- a\n\nwords\n\n- b');
  });
  it('steps over the neighbour by the keyboard', () => {
    const t = of('a\n\n- b\n  - c\n\nd');
    t.l.apply(step(t, t.l.length, -1)!.change.edits);
    expect(t.l.all()).toBe('a\n\nd\n\n- b\n  - c');
  });
  it('puts nothing between a heading and the line that underlines it', () => {
    const s = 'Low\n---\n\nmiddle\n\ndrag me\n\nend';
    expect(go(s, 5, 1)).toBe('Low\n---\ndrag me\n\nmiddle\n\nend');
    expect(go('a\n\nTop\n===\nb', 0, 3)).toBe('Top\n===\n\na\n\nb');
  });
  it('never loses or adds a word in many random moves', () => {
    const next = random(3),
      lines = [
        'a',
        'b c',
        '',
        '',
        '- one',
        '  - two',
        '1. x',
        '2. y',
        '| a | b |',
        '| - | - |',
        '| c | |',
        '```',
        '# H',
        '> q',
        '---',
        '  room',
      ];
    for (let i = 0; i < 20_000; i++) {
      const s = Array.from({ length: 2 + Math.floor(next() * 12) }, () => lines[Math.floor(next() * lines.length)]).join('\n'),
        t = of(s),
        block = blockAt(t, Math.floor(next() * t.l.count));
      if (!block) continue;
      const r = moveTo(t, block, Math.floor(next() * (t.l.count + 1)));
      if (!r) continue;
      t.l.apply(r.change.edits);
      const words = (x: string) =>
        x
          .split('\n')
          .map((line) => line.trim().replace(/^\d+\./, '0.'))
          .filter(Boolean)
          .sort()
          .join('\n');
      expect(words(t.l.all()), JSON.stringify(s)).toBe(words(s));
    }
  });
});
