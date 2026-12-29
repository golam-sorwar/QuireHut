import { describe, expect, it } from 'vitest';
import { paginate, type Item } from '@/words/paginate';

const text = (n: number, more: Partial<Item> = {}): Item => ({
  before: 0,
  after: 5,
  lines: Array<number>(n).fill(10),
  text: true,
  ...more,
});
const hundred = () => 100;
const turned = (items: Item[], room = hundred) => paginate(items, room).turns.map((t) => [t.item, t.line]);

describe('pages while writing', () => {
  it('fills a page and goes on with the next line', () => {
    const laid = paginate([text(4), text(4), text(4)], hundred);
    // The third would begin at 90, so its page ends there.
    expect(laid.turns).toEqual([{ item: 2, line: 0, from: 90, room: 0 }]);
    // 40 + 5 + 40. Only one line of the third would fit, and that never stands alone.
    expect(laid.filled).toEqual([85, 40]);
    expect(laid.on).toEqual([0, 0, 1]);
  });
  it('divides a paragraph, but keeps two lines on both sides', () => {
    expect(turned([text(7), text(4)])).toEqual([[1, 2]]);
    // Three of four lines would fit. The last one takes another one with it.
    expect(turned([text(6), text(4)])).toEqual([[1, 2]]);
    expect(turned([text(7), text(3)])).toEqual([[1, 0]]);
  });
  it('keeps a heading with the text after it', () => {
    const items = [text(6), text(1, { tied: true, before: 5 }), text(8)];
    expect(turned(items)).toEqual([[1, 0]]);
    items[0] = text(5);
    expect(turned(items)).toEqual([[2, 2]]);
  });
  it('starts a new page where someone asked for it, but never an empty one first', () => {
    expect(turned([text(1, { breaks: true }), text(1), text(1, { breaks: true })])).toEqual([[2, 0]]);
  });
  it('leaves out the room before a paragraph only after a page that was full', () => {
    const room = { before: 20 };
    expect(paginate([text(9), text(2, room)], hundred).filled).toEqual([90, 20]);
    expect(paginate([text(9), text(2, { ...room, breaks: true })], hundred).filled).toEqual([90, 40]);
  });
  it('ends the page with a paragraph that has a page break in it, also twice', () => {
    expect(turned([text(1, { ends: true }), text(1, { ends: true }), text(1)])).toEqual([
      [1, 0],
      [2, 0],
    ]);
  });
  it('counts only the larger room between two paragraphs where the file says so', () => {
    const items = [text(1, { after: 8 }), text(1, { before: 10 })];
    expect(paginate(items, hundred).filled).toEqual([38]);
    expect(paginate(items, hundred, true).filled).toEqual([30]);
  });
  it('moves rows and pictures as a whole', () => {
    const table: Item = { before: 0, after: 0, lines: [30, 30, 30, 30] };
    expect(turned([table])).toEqual([[0, 3]]);
    const picture: Item = { before: 0, after: 0, lines: [60] };
    expect(turned([text(5), picture])).toEqual([[1, 0]]);
  });
  it('shows something that is taller than a page and always comes to an end', () => {
    const tall: Item = { before: 0, after: 0, lines: [250] };
    expect(turned([text(1), tall, text(1)])).toEqual([
      [1, 0],
      [2, 0],
    ]);
    expect(paginate([text(3)], () => 1).turns).toHaveLength(2);
  });
  it('holds these rules for many documents', () => {
    let n = 7;
    const pick = (most: number) => (n = (n * 48271) % 2147483647) % most;
    for (let round = 0; round < 400; round++) {
      const items = Array.from({ length: 1 + pick(30) }, (): Item => {
        const more = { before: pick(3) * 4, after: pick(3) * 4, breaks: !pick(12), tied: !pick(5) };
        return pick(6) ? text(1 + pick(14), more) : { ...more, lines: Array.from({ length: 1 + pick(6) }, () => 5 + pick(60)) };
      });
      const room = (page: number) => 90 + (page % 3) * 15;
      const { filled, turns, on } = paginate(items, room);
      expect(filled).toHaveLength(turns.length + 1);
      filled.forEach((h, i) => {
        const start = turns[i - 1];
        const alone = start && items[start.item]!.lines[start.line]! > room(i);
        if (!alone) expect(h).toBeLessThanOrEqual(room(i) + 0.5);
      });
      turns.forEach((t, i) => {
        const before = turns[i - 1];
        // Every page goes on after the one before it.
        if (before) expect(t.item > before.item || t.line > before.line).toBe(true);
        const own = items[t.item]!;
        if (own.text && t.line) expect([t.line, own.lines.length - t.line].every((k) => k > 1)).toBe(true);
      });
      expect(on).toHaveLength(items.length);
      on.forEach((p, i) => i && expect(p).toBeGreaterThanOrEqual(on[i - 1]!));
      items.forEach((it, i) => it.breaks && i && expect(turns.some((t) => t.item === i && !t.line) || !on[i]).toBe(true));
    }
  });
});

it('keeps a paragraph with a next one that has a single line', () => {
  expect(turned([text(6), text(3, { tied: true }), text(1)])).toEqual([[1, 0]]);
});
