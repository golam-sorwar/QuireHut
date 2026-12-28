import { describe, expect, it } from 'vitest';
import { cut, parse, serialize, shownText } from '@/lib/markdown/inline';

const looks = (s: string) => parse(s).map((l) => [l.text, l.marks.map((m) => m.look).join('+')]);
/** The same numbers in every run. */
export function random(seed: number) {
  let n = seed;
  return () => {
    n = (n * 1664525 + 1013904223) >>> 0;
    return n / 2 ** 32;
  };
}
describe('words of a line as they are read', () => {
  it('hides only signs that belong together', () => {
    expect(looks('a **b** *c* _d_ ~~e~~ ==f== <u>g</u> `h*`')).toEqual([
      ['a ', ''],
      ['b', 'strong'],
      [' ', ''],
      ['c', 'em'],
      [' ', ''],
      ['d', 'em'],
      [' ', ''],
      ['e', 'strike'],
      [' ', ''],
      ['f', 'mark'],
      [' ', ''],
      ['g', 'under'],
      [' ', ''],
      ['h*', 'code'],
    ]);
    expect(looks('***both***')).toEqual([['both', 'em+strong']]);
    expect(looks('**a *b* c**')).toEqual([
      ['a ', 'strong'],
      ['b', 'strong+em'],
      [' c', 'strong'],
    ]);
  });
  it('reads raised and lowered words, also inside of each other', () => {
    expect(looks('x<sup>2</sup> H<sub>**2**</sub>O')).toEqual([
      ['x', ''],
      ['2', 'sup'],
      [' H', ''],
      ['2', 'sub+strong'],
      ['O', ''],
    ]);
  });
  it('leaves what is no pair as it is written', () => {
    for (const s of [
      '2 * 3 * 4',
      'snake_case_name',
      '**open',
      'a ** b **',
      '[no link]',
      '[](empty)',
      '`one',
      '<u></u>',
      '<sup>1',
      '<sup>1</sub>',
      '~a~',
      '$a*b*c$',
      '<b>x</b>',
    ])
      expect(shownText(parse(s))).toBe(s);
  });
  it('knows links, pictures, notes and addresses', () => {
    expect(parse('[**a** b](x.md "t")').map((l) => [l.text, l.marks[0]!.to, l.marks.length])).toEqual([
      ['a', 'x.md', 2],
      [' b', 'x.md', 1],
    ]);
    expect(parse('![Hill](assets/a.png)[[Shopping|list]]').map((l) => [l.kind, l.text, l.to])).toEqual([
      ['picture', 'Hill', 'assets/a.png'],
      ['note', 'list', 'Shopping'],
    ]);
    expect(parse('see https://a.example/x_y_z.').map((l) => [l.text, l.address])).toEqual([
      ['see ', undefined],
      ['https://a.example/x_y_z', true],
      ['.', undefined],
    ]);
  });
  it('gives back every line exactly as it was, whatever is written in it', () => {
    const bits = [
      '*',
      '**',
      '_',
      '__',
      '~~',
      '==',
      '`',
      '``',
      '[',
      ']',
      '(',
      ')',
      '[[',
      ']]',
      '![',
      '](a.png)',
      '](b "c")',
      '<u>',
      '</u>',
      '<sup>',
      '</sup>',
      '<br>',
      '<https://a.b>',
      '\\',
      '\\*',
      '|',
      ' ',
      '  ',
      'a',
      'word',
      '中',
      '🍐',
      'é',
      '.',
      '!',
      'https://x.y/z',
      '$',
      '&amp;',
      '-',
      '\t',
    ];
    const next = random(7);
    // One comparison for the first line that is wrong. A comparison for each of them takes longer than reading them.
    let wrong: unknown;
    for (let i = 0; i < 40_000 && !wrong; i++) {
      const s = Array.from({ length: 1 + Math.floor(next() * 14) }, () => bits[Math.floor(next() * bits.length)]).join('');
      for (const cell of [false, true]) {
        const list = parse(s, cell);
        const [a, b] = cut(list, Math.floor(next() * (s.length + 1)));
        if (serialize(list) !== s || list.some((l) => !s.startsWith(l.src, l.at)) || shownText([...a, ...b]) !== shownText(list))
          wrong ??= { line: s, cell, list };
      }
    }
    expect(wrong).toBeUndefined();
  });
  it('reads a very long line quickly, also when it is written to take long', () => {
    const start = performance.now();
    for (const bit of [
      '[',
      '[[',
      '`[',
      '[`',
      '[[a',
      '[*',
      '<u>',
      '<u></u',
      '<sup>',
      '<sup></sup',
      '`>[<a ',
      '![',
      '<!--',
      '*a**',
      '$',
    ]) {
      const s = bit.repeat(Math.floor(19_990 / bit.length));
      expect(serialize(parse(s)) === s, bit).toBe(true);
    }
    // Looking for the end of each sign alone took several seconds.
    expect(performance.now() - start).toBeLessThan(1500);
  });
});
