import { describe, expect, it } from 'vitest';
import { together } from '@/notes/share/words';
import { fresh, own, templates } from '@/notes/templates';
import { note } from './workspace-examples';

describe('a note that is printed or saved in another format', () => {
  it('gets its title, keeps its header for the author and loses only the signs of links between notes', () => {
    const text =
      '---\r\nauthor: Aoife\r\n---\r\nSee [[Trip|the way]] and [[Bread#Day]].\r\n\r\n`[[code]]`\r\n```\r\n[[same]]\r\n```\r\n';
    expect(together([{ title: 'Plan *A*', text }])).toBe(
      '---\nauthor: Aoife\n---\n# Plan \\*A\\*\n\nSee the way and Bread#Day.\n\n`[[code]]`\n```\n[[same]]\n```\n',
    );
    expect(together([{ title: 'Trip', text: '# Trip\n\nNine.' }])).toBe('# Trip\n\nNine.\n');
    expect(together([{ title: '', text: 'Only words' }])).toBe('Only words\n');
  });
  it('joins several notes in their order, each under its title', () => {
    expect(
      together([
        { title: 'One', text: '---\na: b\n---\nfirst\n' },
        { title: 'Two', text: '# Two\nsecond' },
      ]),
    ).toBe('# One\n\nfirst\n\n# Two\nsecond\n');
  });
});
it('starts a note from another one with open ticks and without being a template itself', () => {
  const from = { ...note, title: 'Week', text: '- [x] a\n  1. [X] b\n`[x]`', tags: ['template', 'home'] };
  expect(own([note, from])).toEqual([from]);
  expect(fresh(from)).toEqual({ title: 'Week', text: '- [ ] a\n  1. [ ] b\n`[x]`', tags: ['home'] });
  expect(templates.map((t) => t.name)).toContain('Shopping list');
});
