import { describe, expect, it } from 'vitest';
import { Lines, type Span } from '@/lib/markdown/text';
import {
  back,
  block,
  copied,
  enter,
  format,
  forward,
  kindOf,
  relink,
  tab,
  typeText,
  type Pending,
  type Result,
} from '@/notes/write/edits';
import { parse, shownText } from '@/lib/markdown/inline';
import * as tables from '@/lib/markdown/table';
import { noteText, regionAt, shapeOf, type Text } from '@/notes/write/shapes';

/** The cursor in the examples. Two of them hold a selection. */
const C = '‸';
export const textOf = (all: string, end = '\n'): Text => noteText(new Lines(all), end);
interface Note extends Span {
  text: string;
  pending?: Pending;
}
function given(s: string): Note {
  const start = s.indexOf(C),
    rest = s.replace(C, ''),
    end = rest.indexOf(C);
  return { text: rest.replace(C, ''), start, end: end < 0 ? start : end };
}
const shown = (n: Note) =>
  n.start === n.end
    ? n.text.slice(0, n.start) + C + n.text.slice(n.start)
    : n.text.slice(0, n.start) + C + n.text.slice(n.start, n.end) + C + n.text.slice(n.end);
type Act = (t: Text, s: Span, p?: Pending) => Result | Span | { pending: Pending } | null;
function run(n: Note, act: Act): Note {
  const t = textOf(n.text),
    r = act(t, n, n.pending);
  if (!r) return n;
  if ('change' in r) {
    t.l.apply(r.change.edits);
    return { text: t.l.all(), ...r.change.selection, pending: r.pending };
  }
  if ('pending' in r) return { ...n, pending: r.pending };
  return { text: n.text, start: r.start, end: r.end };
}
/** Types like a person: one letter after the other. */
const type =
  (words: string): ((n: Note) => Note) =>
  (n) =>
    Array.from(words).reduce((now, c) => run(now, c === '\n' ? (t, s) => enter(t, s) : (t, s, p) => typeText(t, s, c, p)), n);
const examples = (list: [string, string][], f: (n: Note) => Note) => {
  for (const [from, to] of list) expect(shown(f(given(from))), JSON.stringify(from)).toBe(to);
};

describe('typing in a note that is shown finished', () => {
  it('goes on in the look of the word before', () => {
    examples(
      [
        ['a **b‸** c', 'a **bxy‸** c'],
        ['a **b**‸ c', 'a **b**xy‸ c'],
        ['a ‸**b** c', 'a xy‸**b** c'],
        ['‸**b** c', 'xy‸**b** c'],
        ['[a](b.md)‸', '[a](b.md)xy‸'],
        ['[a‸b](b.md)', '[axy‸b](b.md)'],
        ['| a‸ | b |\n| - | - |', '| axy‸ | b |\n| - | - |'],
      ],
      type('xy'),
    );
  });
  it('keeps formatting over a space at its end', () => {
    expect(shown(type(' two three')(given('**one‸**')))).toBe('**one two three‸**');
    expect(shown(type(' two')(given('*one‸* end')))).toBe('*one two‸* end');
  });
  it('makes a list, a tick box, a heading and a quote of their signs', () => {
    expect(type('- milk\nbread')(given(C)).text).toBe('- milk\n- bread');
    expect(type('[ ] milk\neggs')(given(C)).text).toBe('- [ ] milk\n- [ ] eggs');
    expect(type('[] milk')(given(C)).text).toBe('- [ ] milk');
    expect(shapeOf(textOf('## Plan'), 0)).toMatchObject({ kind: 'head', level: 2, lead: 3 });
    expect(type('> said')(given(C)).text).toBe('> said');
    expect(shown(type('```')(given(C)))).toBe('```‸\n\n```');
  });
  it('escapes a pipe inside a table so that the table keeps its cells', () => {
    examples([['| a‸ | b |\n| - | - |', '| a\\|‸ | b |\n| - | - |']], type('|'));
  });
  it('writes into code exactly what is typed', () => {
    examples([['```\na‸b\n```', '```\na*x*‸b\n```']], type('*x*'));
  });
  it('replaces a selection that crosses formatting without leaving loose signs', () => {
    examples(
      [
        ['a **b‸c** d‸e', 'a **bx‸**e'],
        ['a‸ **bc‸d** e', 'ax‸**d** e'],
        ['one **t‸wo**\n\nthr‸ee', 'one **tx‸**ee'],
      ],
      type('x'),
    );
  });
});
describe('Enter, Backspace and Delete', () => {
  it('Enter begins a new paragraph, item or row', () => {
    examples(
      [
        ['one‸ two', 'one\n\n‸two'],
        ['- one‸', '- one\n- ‸'],
        ['- ‸', '‸'],
        ['> a‸', '> a\n> ‸'],
        ['## Head‸', '## Head\n\n‸'],
        ['**one‸ two**', '**one**\n\n‸**two**'],
      ],
      (n) => run(n, (t, s) => enter(t, s)),
    );
  });
  it('Shift and Enter stays in the paragraph', () => {
    examples([['one‸ two', 'one  \n‸two']], (n) => run(n, (t, s) => enter(t, s, true)));
  });
  it('Backspace takes one letter as a person sees it', () => {
    examples(
      [
        ['a **b‸** c', 'a ‸ c'],
        ['a **bc**‸ d', 'a **b‸** d'],
        ['family 👨‍👩‍👧‸!', 'family ‸!'],
        ['## ‸Head', '‸Head'],
        ['- ‸one', '‸one'],
        ['  - ‸one', '- ‸one'],
        ['> ‸a', '‸a'],
        ['one\n\n‸two', 'one‸two'],
        ['**one**\n\n‸two', '**one‸**two'],
        ['| a | ‸b |\n| - | - |', '| a | ‸b |\n| - | - |'],
        ['a\n\n---\n‸b', 'a\n\n‸b'],
      ],
      (n) => run(n, (t, s) => back(t, s)),
    );
  });
  it('Delete at the end of a line brings up the next one without its signs', () => {
    examples(
      [
        ['one‸\n\ntwo', 'one‸two'],
        ['- one‸\n- two', '- one‸two'],
        ['a‸b', 'a‸'],
      ],
      (n) => run(n, (t, s) => forward(t, s)),
    );
  });
  it('a selection over a part of a table empties cells and keeps the table', () => {
    const n = run(given('a‸b\n\n| c | d |\n| - | - |\n| e‸ | f |\n\nend'), (t, s) => typeText(t, s, ''));
    expect(n.text).toMatch(/^a[\s\S]*\|\s+\|\s+\|\n\| - \| - \|\n\|\s+\| f \|\n\nend$/);
  });
});
describe('formatting', () => {
  const by = (look: Parameters<typeof format>[2]) => (n: Note) => run(n, (t, s, p) => format(t, s, look, p));
  it('puts signs around words, not around the room beside them', () => {
    examples(
      [
        ['a ‸b c‸ d', 'a **‸b c‸** d'],
        ['a‸ b ‸c', 'a‸ **b** ‸c'],
        ['a **‸b‸** c', 'a ‸b‸ c'],
        ['**a ‸b‸ c**', '**a** ‸b‸ **c**'],
      ],
      by('strong'),
    );
  });
  it('a second press gives back the line as it was', () => {
    for (const look of ['strong', 'em', 'strike', 'mark', 'under', 'code'] as const)
      for (const s of ['one ‸two‸ three', '‸one two three‸', 'on‸e t‸wo', '- ‸milk‸', '| ‸a‸ | b |\n| - | - |']) {
        const first = given(s),
          on = by(look)(first);
        expect(on.text, look + s).not.toBe(first.text);
        expect(by(look)(on).text, look + s).toBe(first.text);
      }
  });
  it('without a selection the next letters get it', () => {
    expect(shown(type('new')(by('strong')(given('a ‸ b'))))).toBe('a **new‸** b');
  });
  it('formats each line and each cell on its own', () => {
    expect(by('strong')(given('‸one\n\n- two\n\n| a | b |\n| - | - |‸')).text).toBe(
      '**one**\n\n- **two**\n\n| **a** | **b** |\n| - | - |',
    );
  });
});

describe('lines and blocks', () => {
  it('makes headings, lists and paragraphs of each other', () => {
    const by = (kind: Parameters<typeof kindOf>[2]) => (n: Note) => run(n, (t, s) => kindOf(t, s, kind));
    examples(
      [
        [C, '## ' + C],
        ['# on‸e', '## on‸e'],
        ['## on‸e', 'on‸e'],
        ['- [ ] a‸', '## a‸'],
        ['Head‸\n===\nx', '## Head‸\nx'],
      ],
      by(2),
    );
    examples(
      [
        ['‸a\n\nb‸', '- ‸a\n- b‸'],
        ['‸- a\n- b‸', '‸a\n\nb‸'],
        ['1. a‸', '- a‸'],
        ['a‸\nb', '- a‸\n\nb'],
      ],
      by('bullets'),
    );
    examples([['‸a\nb\nc‸', '1. ‸a\n2. b\n3. c‸']], by('numbers'));
    examples([['  - a‸', '  - [ ] a‸']], by('tasks'));
    examples(
      [
        ['a‸', '> a‸'],
        ['> a‸', 'a‸'],
      ],
      by('quote'),
    );
    examples([['| a‸ | b |\n| - | - |', '| a‸ | b |\n| - | - |']], by('bullets'));
  });
  it('puts a table below the words with room around it', () => {
    const add = (n: Note) => run(n, (t, s) => block(t, s.end, '| a |\n| - |', 2, 3));
    examples(
      [
        ['one‸ two\nend', 'one two\n\n| ‸a‸ |\n| - |\n\nend'],
        ['one\n\n‸\n\nend', 'one\n\n| ‸a‸ |\n| - |\n\nend'],
        [C, '| ‸a‸ |\n| - |\n\n'],
      ],
      add,
    );
    // The content of a dropped file is no part of the words around it, and a table stays one.
    examples(
      [
        ['one‸ two\nend', 'one two\n\n# Tea\n\nGreen‸\n\nend'],
        ['| a‸ |\n| - |\n| b |', '| a |\n| - |\n| b |\n\n# Tea\n\nGreen‸\n\n'],
      ],
      (n) => run(n, (t, s) => block(t, s.end, '# Tea\n\nGreen')),
    );
  });
  it('Tab goes to the next cell and makes a new row behind the last one', () => {
    const next = (n: Note) => run(n, (t, s) => tab(t, s, 1) ?? null);
    examples(
      [
        ['| a‸ | b |\n| - | - |', '| a | ‸b‸ |\n| - | - |'],
        ['| a | b |\n| - | - |\n| c | d‸ |', '| a | b |\n| - | - |\n| c | d |\n| ‸ |  |'],
        ['- a\n- b‸', '- a\n  - b‸'],
      ],
      next,
    );
  });
  it('words in an empty line below a list or a table do not become a part of it', () => {
    examples(
      [
        ['- a\n‸', '- a\n\nx‸'],
        ['| a |\n| - |\n‸', '| a |\n| - |\n\nx‸'],
        ['a  \n‸', 'a  \nx‸'],
      ],
      type('x'),
    );
  });
  it('changes and removes the address of a link and keeps its words', () => {
    examples([['a [b‸ *c*](d.md "t") e', 'a [‸b *c*](<x y> "t") e']], (n) => run(n, (t, s) => relink(t, s.end, 'x y')));
    examples([['a [b‸ *c*](d.md) e', 'a ‸b *c* e']], (n) => run(n, (t, s) => relink(t, s.end, null)));
  });
});

describe('lines whose signs nobody sees', () => {
  it('puts words behind the line that closes code, a formula or properties on a line of their own', () => {
    examples(
      [
        ['```\na\n```‸\n\nb', '```\na\n```\nhello‸\n\nb'],
        ['```\na\n```‸\nb', '```\na\n```\nhello‸\n\nb'],
        ['```\na\n```‸', '```\na\n```\nhello‸'],
        ['$$\na\n$$‸\n\nb', '$$\na\n$$\nhello‸\n\nb'],
        ['$$\na\n‸$$\n\nb', '$$\na\n$$\nhello‸\n\nb'],
        ['---\na: b\n---‸\nb', '---\na: b\n---\nhello‸\n\nb'],
        ['> ```\n> a\n> ```‸', '> ```\n> a\n> ```\nhello‸'],
        ['Low\n---‸\nb', 'Low\n---\nhello‸\n\nb'],
      ],
      type('hello'),
    );
    // Also when a selection that begins there is replaced, or several lines are pasted.
    examples([['```\na\n```‸\n\nb‸\nc', '```\na\n```\nx‸\n\nc']], (n) => run(n, (t, s) => typeText(t, s, 'x')));
    examples([['```\na\n```‸\nb', '```\na\n```\nx\ny‸\n\nb']], (n) => run(n, (t, s) => typeText(t, s, 'x\ny')));
    // The first line and the words between are written in as ever.
    examples(
      [
        ['```‸\na\n```', '```j‸\na\n```'],
        ['```\na‸\n```', '```\naj‸\n```'],
      ],
      type('j'),
    );
  });
  it('writes above a line across the page without making a heading of the words', () => {
    examples(
      [
        ['‸\n---', 'hi‸\n\n---'],
        ['a\n\n‸\n---\nb', 'a\n\nhi‸\n\n---\nb'],
        ['a\n‸\n---', 'a\n\nhi‸\n\n---'],
        ['> ‸\n> ---', '> hi‸\n>\n> ---'],
        ['‸\n===', 'hi‸\n\n==='],
        ['‸\n\n---', 'hi‸\n\n---'],
        ['A‸\n---', 'Ahi‸\n---'],
      ],
      type('hi'),
    );
    examples([['‸\n---', 'x\ny‸\n\n---']], (n) => run(n, (t, s) => typeText(t, s, 'x\ny')));
  });
  it('keeps the end of every line when a selection with mixed ones becomes a list, a quote or a heading', () => {
    const source = 'aa\r\nbb\ncc\r\ndd\n';
    const made = (from: string, want: Parameters<typeof kindOf>[2], ends: string) => {
      const t = textOf(from, ends);
      t.l.apply(kindOf(t, { start: 0, end: from.length - 1 }, want)!.change.edits);
      return t.l.all();
    };
    for (const ends of ['\n', '\r\n']) {
      expect(made(source, 'bullets', ends)).toBe('- aa\r\n- bb\n- cc\r\n- dd\n');
      expect(made(source, 'quote', ends)).toBe('> aa\r\n> bb\n> cc\r\n> dd\n');
      expect(made(source, 2, ends)).toBe('## aa\r\n## bb\n## cc\r\n## dd\n');
      expect(made('- aa\r\n- bb\n- cc', 'quote', ends)).toBe('> - aa\r\n> - bb\n> - cc');
    }
  });
});
describe('a pipe in code in a table', () => {
  const row = (s: string) => `| A | B |\n| - | - |\n${s}`;
  const cells = (n: Note) => tables.cells(n.text.split('\n')[2]!).map((c) => c.text);
  it('never divides the cell', () => {
    examples([[row('| ‸c \\| d‸ | last |'), row('| `‸c \\| d‸` | last |')]], (n) => run(n, (t, s) => format(t, s, 'code')));
    examples([[row('| `‸c \\| d‸` | last |'), row('| ‸c \\| d‸ | last |')]], (n) => run(n, (t, s) => format(t, s, 'code')));
    examples([[row('| `x‸y` | keep |'), row('| `x\\|‸y` | keep |')]], type('|'));
    examples([[row('| `x‸y` | keep |'), row('| `x\\a‸y` | keep |')]], type('\\a'));
  });
  it('keeps the cell whole when a backslash comes before the pipe', () => {
    examples([[row('| `a‸\\|b` | keep |'), row('| `a\\‸`\\|`b` | keep |')]], type('\\'));
    examples([[row('| `a\\‸` | keep |'), row('| `a\\`\\|‸ | keep |')]], type('|'));
    examples([[row('| `a\\x‸\\|b` | keep |'), row('| `a\\‸`\\|`b` | keep |')]], (n) => run(n, (t, s) => back(t, s)));
    examples([[row('| `a\\‸xy‸\\|b` | keep |'), row('| `a\\‸`\\|`b` | keep |')]], (n) => run(n, (t, s) => typeText(t, s, '')));
  });
  it('keeps the cell and every letter whatever is written into code in it', () => {
    const next = random(11),
      parts = ['a', '\\', '\\|', 'b c', '|'],
      wrong: string[] = [];
    for (let k = 0; k < 1500; k++) {
      let n: Note = { text: row('| `x` | keep |'), start: 0, end: 0 };
      n.start = n.end = n.text.indexOf('x') + 1;
      let words = 'x';
      for (let turn = 0; turn < 5; turn++) {
        const add = parts[Math.floor(next() * parts.length)]!;
        n = type(add)(n);
        words += add;
      }
      const own = cells(n);
      if (own.length !== 2 || own[1] !== 'keep' || shownText(parse(own[0]!, true)) !== words) wrong.push(words + ' → ' + n.text);
    }
    expect(wrong[0]).toBeUndefined();
  });
  it('is one letter for the cursor and for deleting', () => {
    const text = row('| `x \\| y` | keep |');
    for (let at = text.indexOf('x'); at <= text.indexOf('y'); at++) {
      const n = type('Q')({ text, start: at, end: at });
      expect(cells(n), n.text).toHaveLength(2);
      expect(n.text).toContain('\\|');
    }
    examples([[row('| `x \\|‸ y` | keep |'), row('| `x ‸ y` | keep |')]], (n) => run(n, (t, s) => back(t, s)));
    examples([[row('| `x ‸\\| y` | keep |'), row('| `x ‸ y` | keep |')]], (n) => run(n, (t, s) => forward(t, s)));
  });
});
it('copies words without loose signs, and whole lines as they are written', () => {
  const copy = (s: string) => {
    const n = given(s);
    return copied(textOf(n.text), n);
  };
  expect(copy('‸a **bo‸ld** c')).toBe('a **bo**');
  expect(copy('a **b‸ol‸d** c')).toBe('**ol**');
  expect(copy('a **bo‸ld** c‸')).toBe('**ld** c');
  expect(copy('‸- a **bo‸ld**')).toBe('- a **bo**');
  expect(copy('a [b‸c](x.md) d‸')).toBe('[c](x.md) d');
  expect(copy('# a `b‸c`\n\n- x\n- *d‸e*')).toBe('`c`\n\n- x\n- *d*');
  expect(copy('‸| a | **b** |\n| - | - |\n| c | d |‸\n')).toBe('| a | **b** |\n| - | - |\n| c | d |');
  expect(copy('```\na **b‸c** d‸\n```')).toBe('c** d');
  expect(copy('‸a __b__  \r\n*c*‸')).toBe('a __b__  \r\n*c*');
});

/** The same numbers in every run. */
function random(seed: number) {
  let n = seed;
  return () => {
    n = (n * 1664525 + 1013904223) >>> 0;
    return n / 2 ** 32;
  };
}
/** One comparison for each of many thousand steps costs more than the steps. Only a wrong one is written down. */
function sure(ok: boolean, told: unknown[]) {
  if (!ok) expect.fail(JSON.stringify(told));
}
describe('many random edits', () => {
  it('leave every line that was not touched exactly as it was', () => {
    const next = random(42),
      pick = <T>(list: readonly T[]) => list[Math.floor(next() * list.length)]!;
    const lines = [
      '# A heading',
      'Setext',
      '===',
      '',
      '',
      'Plain *words* with **weight** and `code`.',
      '- one',
      '- [ ] two',
      '  - [x] deep **er**',
      '1. first',
      '2. second',
      '> quoted _words_',
      '> > twice',
      '| a | **b** |',
      '| --- | :-: |',
      '| c \\| d | |',
      '```js',
      'const a = `*`;',
      '```',
      '---',
      '$$',
      'a*b*c',
      '$$',
      '[link](a.md "t") end',
      '![Hill](assets/a.png)',
      '[[Other|name]] and https://a.example/x_y',
      '  two spaces  ',
      'trail\\',
      '<b>html</b>',
      '\ttab',
      'a ** b * c __ d',
      '🍐 é 中文',
      '* * *',
      '[^1]: note',
      '~~a~~==b==',
      '<!--',
      '-->',
    ];
    const words = [
      'a',
      ' ',
      'word',
      '*',
      '**',
      '`',
      '[',
      ']',
      '|',
      '- ',
      '#',
      '\\',
      '🍐',
      'é',
      '\n',
      'x\ny',
      '_',
      '~~',
      '<u>',
      '$',
      '>',
    ];
    for (let round = 0; round < 6000; round++) {
      const ends = pick(['\n', '\r\n']);
      const n = 1 + Math.floor(next() * 14);
      const source = Array.from({ length: n }, () => pick(lines)).join(ends);
      let t = textOf(source, ends);
      let pending: Pending | undefined;
      let now: Span = { start: 0, end: 0 };
      for (let k = 0; k < 6; k++) {
        const old = t.l.all(),
          size = old.length;
        if (k % 3 === 0) {
          const place = () => {
            const line = Math.floor(next() * t.l.count),
              r = regionAt(t, t.l.start(line) + Math.floor(next() * (t.l.text[line]!.length + 1)));
            const at = t.l.start(r.line) + r.from + Math.floor(next() * (r.to - r.from + 1));
            // Nobody can put the cursor into the middle of a letter.
            return /^[\uDC00-\uDFFF]/.test(t.l.slice(at, at + 1)) ? at - 1 : at;
          };
          const a = place(),
            b = next() < 0.6 ? a : place();
          now = { start: Math.min(a, b), end: Math.max(a, b) };
          pending = undefined;
        }
        const act = Math.floor(next() * 9),
          look = pick(['strong', 'em', 'strike', 'mark', 'under', 'code'] as const);
        const r =
          act < 3
            ? typeText(t, now, pick(words), pending)
            : act === 3
              ? enter(t, now, next() < 0.3)
              : act === 4
                ? back(t, now, pick(['letter', 'word', 'line'] as const))
                : act === 5
                  ? forward(t, now, pick(['letter', 'word', 'line'] as const))
                  : act === 7
                    ? kindOf(t, now, pick(['bullets', 'numbers', 'tasks', 'quote', 0, 1, 2] as const))
                    : act === 8
                      ? (tab(t, now, next() < 0.5 ? 1 : -1) ?? null)
                      : format(t, now, look, pending);

        if (!r) continue;
        if (!('change' in r)) {
          pending = 'pending' in r ? r.pending : undefined;
          if ('start' in r) now = r;
          continue;
        }
        const { edits, selection } = r.change;
        const told = [round, k, act, old, now, edits, selection];
        // Edits stand in order, inside the text, and never cut a letter or a line end in half.
        let last = 0;
        for (const e of edits) {
          sure(e.range.start >= last && e.range.end >= e.range.start && e.range.end <= size, told);
          last = e.range.end;
        }
        // Lines above and below the touched ones, apart from an item's list whose numbers go on.
        const [first, final] = [t.l.line(now.start), t.l.line(now.end)];
        const before = [...t.l.text];
        t.l.apply(edits);
        const all = t.l.all();
        t = textOf(all, ends);
        sure(selection.start >= 0 && selection.end <= all.length, told);
        sure(!/[\uD800-\uDBFF](?![\uDC00-\uDFFF])|(?<![\uD800-\uDBFF])[\uDC00-\uDFFF]/.test(all), told);
        now = { ...selection };
        pending = r.pending;
        // Code or a formula without any words goes away as a whole, with the sign that closes it.
        const [only] = edits;
        if (
          act === 4 &&
          edits.length === 1 &&
          !only!.text &&
          /^\s*(```\w*|\$\$)\s*(```|\$\$)?\s*$/.test(old.slice(only!.range.start, only!.range.end))
        )
          continue;
        const numbered = (s: string) => s.replace(/^((?:[ \t]*>[ ]?)*[ \t]*)\d+([.)])/, '$10$2').replace(/^[ \t]*/, '');
        for (let i = 0; i < first - 3; i++)
          if (!/^\s*\|/.test(before[i]!)) sure(numbered(t.l.text[i]!) === numbered(before[i]!), told);
        const below = before.length - 1 - final;
        for (let i = 0; i < below - 3; i++) {
          const was = before[before.length - 1 - i]!;
          if (!/^\s*\|/.test(was)) sure(numbered(t.l.text[t.l.count - 1 - i]!) === numbered(was), told);
        }
      }
    }
  }, 60_000);
  it('typed letters always stay in the text', () => {
    const next = random(9);
    for (let i = 0; i < 2000; i++) {
      let n: Note = given('One **two *three* four** `five` [six](a.md) end‸.');
      const at = Math.floor(next() * n.text.length);
      const r = regionAt(textOf(n.text), at);
      n = { ...n, start: r.from + at, end: r.from + at };
      const words = Array.from({ length: 5 }, () => 'qz *_`['[Math.floor(next() * 7)]).join('');
      const out = type(words)(n);
      const kept = Array.from(out.text)
        .filter((c) => c === 'q' || c === 'z')
        .join('');
      sure(kept === words.replace(/[^qz]/g, ''), [at, words, out.text]);
    }
  });
});
