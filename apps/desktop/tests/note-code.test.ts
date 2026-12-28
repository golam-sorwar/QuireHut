import { describe, expect, it } from 'vitest';
import { Lines } from '@/lib/markdown/text';
import { readTasks } from '@/notes/board/tasks';
import { links, renamed, spans } from '@/notes/code';
import { together } from '@/notes/share/words';

const rename = (text: string) => {
  const l = new Lines(text);
  l.apply(renamed(l, 'old', 'New'));
  return l.all();
};
const tasks = (text: string) => readTasks({ id: 'n', title: '', revision: '1', text }).map((t) => t.title);
describe('code in a note', () => {
  // The same lines as in crates/broker/src/notebook/relink.rs.
  it.each([
    ['it`s [[Old]] here', 'it`s [[New]] here'],
    ['``[[Old]]`` and ``a ` [[Old]]``', null],
    ['`` ` [[Old]] ` `` [[Old]]', '`` ` [[Old]] ` `` [[New]]'],
    ['\\`[[Old]]\\`', '\\`[[New]]\\`'],
    ['> ```\n> [[Old]]\n> ```\n> [[Old]]', '> ```\n> [[Old]]\n> ```\n> [[New]]'],
    ['> ```\n> [[Old]]\n[[Old]]', '> ```\n> [[Old]]\n[[New]]'],
    ['```code``` one\n[[Old]]', '```code``` one\n[[New]]'],
    ['- ```\n  [[Old]]\n  ```\n- [[Old]]', '- ```\n  [[Old]]\n  ```\n- [[New]]'],
    ['```\n``` js\n[[Old]]', null],
    ['```\n> ```\n[[Old]]', null],
    ['[[old#Day|x]], [[ OLD ]] and [[Older]]', '[[New#Day|x]], [[New ]] and [[Older]]'],
  ])('hides a link from a new title: %s', (text, want) => expect(rename(text)).toBe(want ?? text));
  it('holds no tasks, and words with ticks begin none', () => {
    expect(tasks('```code``` one\n- [ ] a')).toEqual(['a']);
    expect(tasks('- ```\n  - [ ] no\n  ```\n- [ ] a')).toEqual(['a']);
    expect(tasks('> ```\n> - [ ] no\n- [ ] a')).toEqual(['a']);
    expect(tasks('~~~\n```\n- [ ] no\n~~~\n- [ ] a')).toEqual(['a']);
  });
  it('keeps links as they are written when a note is saved in another format', () => {
    expect(together([{ title: '', text: 'it`s [[A|b]] and ``[[c]]``\n> ```\n> [[d]]\n> ```\n[[e]] [[f]]' }])).toBe(
      'it`s b and ``[[c]]``\n> ```\n> [[d]]\n> ```\ne f\n',
    );
  });
  it('is found quickly in a line that is written to take long', () => {
    const start = performance.now();
    for (const s of [
      '`'.repeat(40_000),
      '` '.repeat(20_000),
      '\\'.repeat(40_000) + '`',
      '- '.repeat(20_000),
      '> '.repeat(20_000) + '```',
    ])
      expect([spans(s), [...links([s])], tasks(s)]).toHaveLength(3);
    expect(performance.now() - start).toBeLessThan(1000);
  });
});
describe('words between lines across the page', () => {
  it('are kept when several notes are joined', () => {
    const text = '---\n\nFirst part words\n\n---\n\nSecond part';
    expect(
      together([
        { title: 'One', text },
        { title: 'Two', text: 'x' },
      ]),
    ).toBe('# One\n\n' + text + '\n\n# Two\n\nx\n');
    for (const words of ['Remember: milk\nand more', '\nRemember: milk', '- a: b'])
      expect(
        together([
          { title: 'One', text: '---\n' + words + '\n---\nb' },
          { title: 'Two', text: 'x' },
        ]),
      ).toContain(words.trim());
  });
  it('are left out only when they are a header of another program', () => {
    for (const head of ['tags: [x]', 'tags:\n  - x\n  - y', '# note\ntitle: "A: b"\n\ntags:\n- x'])
      expect(
        together([
          { title: 'One', text: '---\n' + head + '\n---\nb' },
          { title: 'Two', text: 'x' },
        ]),
      ).toBe('# One\n\nb\n\n# Two\n\nx\n');
  });
});
