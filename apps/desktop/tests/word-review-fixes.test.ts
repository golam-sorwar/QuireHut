import { mount } from '@vue/test-utils';
import { nextTick, provide, ref, defineComponent, h } from 'vue';
import { beforeEach, expect, it, vi } from 'vitest';
import InsertMenu from '@/components/work/InsertMenu.vue';
import { clean, words as cleaned } from '@/words/clean';
import { wordEditor } from '@/words/editor';
import { wordKeys } from '@/words/keys';
import { blockStyle, heading } from '@/words/layout';
import { LOOKS, refill } from '@/words/older';
import { rowKeys } from '@/words/rows';
import { dragSelection } from '@/words/drag';
import { place } from '@/words/selection';
import { cut, markers, pasteBlocks, pasteLines, split } from '@/words/runs';
import type { Block, Review } from '@/words/review';

vi.mock('@/lib/store', () => ({ settings: { author: 'Me' } }));
beforeEach(() => document.body.replaceChildren());

const line = (text: string, more: Partial<Block> = {}): Block => ({ text, locked: false, ...more });
function start(blocks: Block[], styles?: Review['styles']) {
  const page = document.createElement('div');
  document.body.append(page);
  const e = wordEditor({ page: () => page, review: () => {}, suggested: () => {} });
  e.loaded.value = { blocks, revision: 'r', comments: true, styles };
  e.blocks.value = blocks;
  e.saved.value = blocks;
  const keys = wordKeys(e, () => {});
  const press = (key: string, more: KeyboardEventInit = {}) => {
    const el = document.createElement('div');
    el.setAttribute('contenteditable', 'true');
    el.dataset.at = String(e.index.value);
    el.textContent = e.selected.value!.text;
    page.replaceChildren(el);
    const s = e.current();
    if (s.start === s.end) place(el, s.from, s.to);
    const event = new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true, ...more });
    Object.defineProperty(event, 'target', { value: el });
    keys(event);
    return event;
  };
  const at = (i: number, from: number, to = from) => {
    e.index.value = i;
    e.span.value = { start: i, end: i, from, to };
  };
  return { ...e, press, at, texts: () => e.blocks.value.map((b) => b.text) };
}

it('takes the last paragraph out of the selection again with Shift and Up', () => {
  const e = start([line('One'), line('Two'), line('Three'), line('Four')]);
  e.at(1, 1);
  e.press('ArrowDown', { shiftKey: true });
  e.press('ArrowDown', { shiftKey: true });
  expect(e.span.value).toEqual({ start: 1, end: 3, from: 1, to: 4 });
  e.press('ArrowUp', { shiftKey: true });
  expect(e.span.value).toEqual({ start: 1, end: 2, from: 1, to: 5 });
  e.press('ArrowUp', { shiftKey: true });
  expect(e.span.value).toEqual({ start: 1, end: 1, from: 1, to: 1 });
  e.press('ArrowUp', { shiftKey: true });
  expect(e.span.value).toEqual({ start: 0, end: 1, from: 0, to: 1 });
});

it('counts every list from one and goes on with a list of the file', () => {
  const one = { kind: 'number', level: 0 } as const,
    deep = { kind: 'number', level: 1 } as const;
  const list = [
    line('a', { list: one }),
    line('b', { list: deep }),
    line('c', { list: one }),
    line('d', { list: deep }),
    line('plain'),
    line('e', { list: one }),
    line('f', { list: { ...one, id: 7 } }),
    line('plain'),
    line('g', { list: { ...one, id: 7 } }),
    line('h', { list: one }),
  ];
  expect(markers(list)).toEqual(['1.', '1.', '2.', '1.', '', '1.', '1.', '', '2.', '3.']);
});

it('keeps the place in the file with the words when a paragraph is split', () => {
  const b = line('Quote', { source: 4, origin: 90, format: { align: 'center', pageBreak: true } });
  const [empty, kept] = split(b, 0);
  expect(empty).toMatchObject({ text: '', like: 4, format: { align: 'center', pageBreak: true } });
  expect(empty.source).toBeUndefined();
  expect(kept).toMatchObject({ text: 'Quote', source: 4 });
  const [left, right] = split(b, 2);
  expect([left.source, left.text, right.source, right.like, right.text]).toEqual([4, 'Qu', undefined, 4, 'ote']);
  expect(split(right, 1)[1].like).toBe(4);
});

it('keeps a heading when the empty line above it is removed', () => {
  const e = start([line('', { source: 0 }), line('Title', { heading: 1, source: 1 })]);
  e.at(1, 0);
  e.press('Backspace');
  expect(e.blocks.value).toHaveLength(1);
  expect(e.blocks.value[0]).toMatchObject({ text: 'Title', heading: 1, source: 1 });
});

it('makes list items of lines that are pasted into a list', () => {
  const item = line('Apples pears', { list: { kind: 'bullet', level: 1, id: 3 }, source: 0 });
  const next = pasteLines(item, 7, pasteBlocks('one\ntwo\nthree '));
  expect(next.map((b) => b.text)).toEqual(['Apples one', 'two', 'three pears']);
  expect(next.every((b) => b.list?.kind === 'bullet' && b.list.level === 1)).toBe(true);
  expect(next.map((b) => b.source)).toEqual([0, undefined, undefined]);
  const title = pasteLines(line('Title', { heading: 1 }), 5, pasteBlocks(' more\nand text'));
  expect(title.map((b) => b.heading)).toEqual([1, undefined]);
});

it('turns the line breaks of other programs into its own and drops what a file cannot hold', () => {
  expect(cleaned('a\u000bb\u0085c\u2028d\fe\r\nf\u0000\u0007g\ud800h\ud83d\ude00')).toBe('a\nb\nc\nd\ne\nfgh\ud83d\ude00');
  expect(pasteBlocks('one\u000btwo\nthree').map((b) => b.text)).toEqual(['one\ntwo', 'three']);
  const table = clean(line('a\u0001', { table: { header: false, rows: [['a\u0001', 'b\u2028c']] } }));
  expect(table.table!.rows).toEqual([['a', 'b\nc']]);
  expect(table.text).toBe('a\tb\nc');
  const same = line('nothing to do');
  expect(clean(same)).toBe(same);
  const e = start([line('x')]);
  e.replace(0, line('x', { comment: 'a\u0003b' }));
  expect(e.selected.value!.comment).toBe('ab');
});

it('refuses what cannot be shown as a suggestion, and says why', () => {
  const e = start([line('One', { source: 0 }), line('Two', { source: 1 })]);
  e.mode.value = 'suggest';
  const before = e.blocks.value;
  e.at(1, 0);
  e.press('Backspace');
  e.at(0, 1);
  e.press('Enter');
  e.span.value = { start: 0, end: 1, from: 1, to: 1 };
  e.press('x');
  expect(e.blocks.value).toBe(before);
  expect(e.message.value).toContain('Switch to Editing');
  // A new paragraph at the end changes no words, also after a suggestion.
  e.at(0, 3);
  e.input('Ones');
  e.at(0, 4);
  e.press('Enter');
  expect(e.texts()).toEqual(['Ones', '', 'Two']);
  expect(e.blocks.value[0]!.before).toBe('One');
});

it('puts nothing in the place of words while suggesting', () => {
  const e = start([line('Hello world', { source: 0 })]);
  e.mode.value = 'suggest';
  const before = e.blocks.value,
    table = line('A', { table: { rows: [['A']], header: false } });
  for (const [from, to] of [
    [0, 5],
    [0, 11],
    [3, 3],
  ] as const) {
    e.message.value = '';
    e.at(0, from, to);
    e.insertItems([table]);
    expect(e.blocks.value).toBe(before);
    expect(e.message.value).toContain('Switch to Editing');
  }
  e.at(0, 11);
  e.insertItems([table]);
  expect(e.texts()).toEqual(['Hello world', 'A']);
});

it('ends a selection of several paragraphs with a plain key or a press', () => {
  const e = start([line('One'), line('Two'), line('Three')]);
  const several = () => {
    e.at(1, 1);
    e.press('ArrowDown', { shiftKey: true });
    expect(e.span.value).toEqual({ start: 1, end: 2, from: 1, to: 5 });
  };
  for (const key of ['ArrowLeft', 'ArrowUp', 'Home', 'PageUp', 'ArrowRight', 'ArrowDown', 'End', 'PageDown']) {
    several();
    e.press(key);
    const back = ['ArrowLeft', 'ArrowUp', 'Home', 'PageUp'].includes(key);
    expect(e.span.value, key).toEqual(back ? { start: 1, end: 1, from: 1, to: 1 } : { start: 2, end: 2, from: 5, to: 5 });
  }
  const { down } = dragSelection(e);
  several();
  down(new MouseEvent('mousedown', { button: 2 }));
  expect(e.span.value!.end).toBe(2);
  const press = new MouseEvent('mousedown');
  Object.defineProperty(press, 'target', { value: document.body });
  down(press);
  e.press('Q');
  expect(e.texts()).toEqual(['One', 'Two', 'Three']);
});

it('leaves the looks of a document with its own heading styles alone', () => {
  const styles = { normal: { sizePt: 11 }, headings: { 1: { sizePt: 30, color: 'FF0000' } }, blocks: [{ para: { sizePt: 11 } }] };
  const e = start([line('Title', { source: 0, format: { italic: true } })], styles);
  e.format(1);
  expect(e.selected.value).toMatchObject({ heading: 1, format: { italic: true } });
  expect(e.selected.value!.format).not.toHaveProperty('bold');
  expect(e.looks.of(e.selected.value!)?.para?.sizePt).toBe(30);
  e.clear();
  expect(e.selected.value!.format!.bold).toBeUndefined();
  e.format(0);
  expect(e.selected.value!.heading).toBeUndefined();
  // Without such a style the look is written with the words, and goes away with it.
  e.format(2);
  expect(e.selected.value!.format).toMatchObject({ bold: true, size: 16 });
  e.format(0);
  expect(e.selected.value!.format!.size).toBeUndefined();
  const own = heading(line('x', { heading: 2, format: { size: 14 } }), 0);
  expect(own.format!.size).toBe(14);
});

it('shows and changes the sides of the paper where text runs from the right', () => {
  const styles = { blocks: [{ para: { rtl: true } }] };
  const e = start([line('שלום', { source: 0, format: { align: 'left' } })], styles);
  const base = e.looks.of(e.selected.value!)?.para;
  expect(blockStyle(e.selected.value!, base)).toMatchObject({ direction: 'rtl', textAlign: 'right' });
  expect(e.activeFormat.value!.format!.align).toBe('right');
  e.mark({ align: 'left' });
  expect(e.selected.value!.format!.align).toBe('right');
  expect(blockStyle(line('שלום'))).toMatchObject({ direction: 'rtl' });
  expect(blockStyle(line('Hello שלום'))).toMatchObject({ direction: 'ltr' });
});

it('turns a line of a file when its words begin from the right', () => {
  const e = start([line('', { source: 0 }), line('English', { source: 1 }), line('שלום', { source: 2 })]);
  const way = (b: Block) => blockStyle(b, e.looks.of(b)?.para).direction;
  e.at(0, 0);
  e.input('שלום');
  expect(way(e.blocks.value[0]!)).toBe('rtl');
  expect(way(line('שלום', { like: 1 }))).toBe('rtl');
  // Here the file says otherwise.
  expect(way(e.blocks.value[2]!)).toBe('ltr');
  expect(way(line('English', { like: 0 }))).toBe('ltr');
});

it('begins a new page after the cursor and not before its line', () => {
  const e = start([line('Before after')]);
  e.at(0, 7);
  e.pageBreak();
  expect(e.texts()).toEqual(['Before ', 'after']);
  expect(e.blocks.value.map((b) => !!b.format?.pageBreak)).toEqual([false, true]);
  e.undo();
  e.at(0, 0);
  e.pageBreak();
  expect(e.blocks.value).toHaveLength(1);
  expect(e.selected.value!.format!.pageBreak).toBe(true);
});

it('takes typing in one cell of a table back in one step', () => {
  const grid = (cell: string) => line(cell, { table: { header: false, rows: [[cell, '']] } });
  const e = start([grid('')]);
  e.typeInto(0, grid('a'), '', 'a', '0:0');
  e.typeInto(0, grid('ab'), 'a', 'ab', '0:0');
  expect(e.back.value).toHaveLength(1);
  e.typeInto(0, line('ab\tc', { table: { header: false, rows: [['ab', 'c']] } }), '', 'c', '0:1');
  expect(e.back.value).toHaveLength(2);
});

it('accepts a recovery copy in which an imported suggestion was refused', () => {
  const file = [
    line('new', { source: 0, locked: true, before: 'old' }),
    line('b', { source: 1, list: { kind: 'bullet', level: 0, id: 5 } }),
  ];
  const old = [line('old', { source: 0, locked: true }), line('b', { source: 1, list: { kind: 'bullet', level: 0 } })];
  const next = refill(old, file)!;
  expect(next[0]!.text).toBe('old');
  expect(next[1]!.list!.id).toBe(5);
  expect(LOOKS).toBeGreaterThan(1);
});

it('takes only the looks from the file again that the window of an unsaved copy did not know', () => {
  const file = [line('One', { source: 0, format: { indent: 720, right: 300, first: -360 } })];
  const old = [line('One', { source: 0, format: {} })];
  expect(refill(old, file, 2)![0]!.format).toEqual({ right: 300, first: -360 });
  expect(refill(old, file)![0]!.format).toEqual({ indent: 720, right: 300, first: -360 });
  expect(refill(old, file, LOOKS)![0]!.format).toEqual({});
});

it('gives paragraphs lasting names, so a new one does not draw the others again', () => {
  const [a, b, c] = [line('a'), line('b'), line('c')];
  const blocks = ref<Block[]>([]) as unknown as { value: Block[] };
  blocks.value = [a, b, c].map((x) => Object.freeze(x));
  const keys = rowKeys(blocks as never);
  const first = [...keys.value];
  const list = blocks.value.slice();
  list.splice(1, 1, Object.freeze(line('b1')), Object.freeze(line('b2')));
  blocks.value = list;
  const next = keys.value;
  expect([next[0], next[1], next[3]]).toEqual(first);
  expect(new Set(next).size).toBe(4);
  blocks.value = [list[0]!, list[0]!];
  expect(new Set(keys.value).size).toBe(2);
});

it('tells a screen reader which choice of the "/" list is meant', async () => {
  const field = document.createElement('div');
  field.setAttribute('contenteditable', 'true');
  field.setAttribute('role', 'textbox');
  field.tabIndex = 0;
  document.body.append(field);
  field.focus();
  const items = [
    { label: 'Table', run: () => {} },
    { label: 'Title', run: () => {} },
  ];
  const ui = mount(InsertMenu, { props: { items, query: '', place: { left: 0, top: 0, bottom: 0 } }, attachTo: document.body });
  await nextTick();
  const named = () => document.getElementById(field.getAttribute('aria-activedescendant')!)?.textContent?.trim();
  expect(named()).toBe('Table');
  (ui.vm as unknown as { key: (e: KeyboardEvent) => boolean }).key(new KeyboardEvent('keydown', { key: 'ArrowDown' }));
  await nextTick();
  expect(named()).toBe('Title');
  ui.unmount();
  expect(field.hasAttribute('aria-activedescendant')).toBe(false);
});

it('hides the tools beside selected words together with their tab', async () => {
  const { tabVisible } = await import('@/lib/shortcuts');
  const { default: SelectionBar } = await import('@/words/SelectionBar.vue');
  const e = start([line('Some words')]);
  const page = document.createElement('div');
  page.innerHTML = '<div data-at="0" contenteditable="true" tabindex="0">Some words</div>';
  document.body.append(page);
  page.querySelector<HTMLElement>('[data-at]')!.focus();
  const shown = ref(true);
  const Host = defineComponent({
    setup() {
      provide(tabVisible as never, shown as never);
      return () => h(SelectionBar, { editor: e as never, page, comments: true });
    },
  });
  const ui = mount(Host, { attachTo: document.body });
  e.span.value = { start: 0, end: 0, from: 0, to: 4 };
  await nextTick();
  await nextTick();
  expect(document.querySelector('.selection-bar')).not.toBeNull();
  shown.value = false;
  await nextTick();
  expect(document.querySelector('.selection-bar')).toBeNull();
  ui.unmount();
});

it('removes several paragraphs down to their last words', () => {
  const list = [line('One', { source: 0 }), line('Two', { source: 1, heading: 2 })];
  expect(cut(list, { start: 0, end: 1, from: 0, to: 1 })).toEqual([expect.objectContaining({ text: 'wo', heading: 2, like: 1 })]);
});
