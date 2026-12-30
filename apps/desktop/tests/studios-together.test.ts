import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import SendTo from '@/components/work/SendTo.vue';
import { answerText, fitsNote } from '@/components/devtools/api/answerText';
import { readReply, type Reply } from '@/components/devtools/api/checks';
import * as bridge from '@/lib/bridge';
import { MASKED_SECRET } from '@/lib/devtools';
import { Lines } from '@/lib/markdown/text';
import { destinations, plainText } from '@/lib/sendTo';
import { reminderInput } from '@/lib/sendTo/route';
import { activeId, notices, reviewedTables, tabs } from '@/lib/store';
import { noteTable } from '@/notes/sheet';
import type { Reminder } from '@/bindings/Reminder';
import DueList from '@/notes/reminders/DueList.vue';
import NoteReminder from '@/notes/reminders/NoteReminder.vue';
import { alerts } from '@/notes/reminders/schedule';
import { asWritten, openAsNewSheet, starting } from '@/spreadsheet/starting';
import type { Block } from '@/words/review';
import { chosenWords } from '@/words/selection';

const reminder: Reminder = {
  id: 'one',
  title: 'Shop',
  date: '2031-03-04',
  time: null,
  zone: 'Europe/Dublin',
  repeat: 'once',
  note: 'n1',
  state: 'waiting',
  shown: [],
  laterUntil: null,
};
const reply = (body: string, mime = 'application/json'): Reply => ({
  status: 200,
  bytes: body.length,
  elapsed: 1,
  headers: [],
  mime,
  body,
});
const note = (body: string, secrets: string[] = [], mime?: string) =>
  answerText(reply(body, mime), readReply(reply(body, mime)), secrets);

describe('an API answer in a note', () => {
  it('keeps numbers and order as they came', () => {
    expect(note('{"b":12345678901234567890,"a":[1.10,true,null,{}],"c":[]}')).toBe(
      '```json\n{\n  "b": 12345678901234567890,\n  "a": [\n    1.10,\n    true,\n    null,\n    {}\n  ],\n  "c": []\n}\n```',
    );
  });
  it('covers secrets, those of this session and those that look like one', () => {
    const text = note(
      '{"token":"abc","deep":[{"password":{"now":"x1"}}],"echo":"Bearer hunter2-long","id":7,"none":{"secret":null}}',
      ['hunter2-long', '', 'x'],
    );
    expect(text).not.toMatch(/abc|x1|hunter2/);
    expect(text).toContain('"id": 7');
    expect(text).toContain('"secret": null');
    expect(text.split(MASKED_SECRET).length).toBe(4);
    const plain = note('hello hunter2-long\npassword=open-sesame-9', ['hunter2-long'], 'text/plain');
    expect(plain).toMatch(/^```\nhello /);
    expect(plain).not.toMatch(/hunter2|sesame/);
  });
  it('can never end its own block', () => {
    const text = note('a\n````\n# Not a heading', [], 'text/plain');
    expect(text.startsWith('`````\n')).toBe(true);
    expect(text.endsWith('\n`````')).toBe(true);
  });
  it('is offered only for an answer a note can hold', () => {
    expect(fitsNote(reply('{}'))).toBe(true);
    expect(fitsNote(reply(' '))).toBe(false);
    expect(fitsNote({ ...reply('{}'), more: true })).toBe(false);
    expect(fitsNote({ ...reply('{}'), binary: true })).toBe(false);
    expect(fitsNote(reply('x'.repeat(100_001)))).toBe(false);
    expect(fitsNote(null)).toBe(false);
  });
});

describe('a table of a note as a sheet', () => {
  const text = [
    '---',
    'title: "a | b"',
    '---',
    '```',
    '| Not | this |',
    '| --- | --- |',
    '```',
    '| Item | Code |',
    '| :--- | ---: |',
    '| **Milk** \\| oat | 007 |',
    '| `a` [shop](https://example.com) | |',
    '',
    '> | Day |',
    '> | --- |',
    '> | Monday |',
  ].join('\r\n');
  const at = (words: string) => noteTable(new Lines(text), text.indexOf(words), 'Shopping');
  it('takes the table at the cursor, or else the first one, as it is read', () => {
    const first = at('title')!;
    expect(first.headers).toEqual(['Item', 'Code']);
    expect(first.rows.map((r) => r.cells)).toEqual([
      ['Milk | oat', '007'],
      ['a shop', ''],
    ]);
    expect(first.columns[1]).toMatchObject({ hasLeadingZeros: true, emptyCount: 1 });
    expect(first.sheetName).toBe('Shopping');
    expect(at('Monday')!.rows.map((r) => r.cells)).toEqual([['Monday']]);
    expect(at('Not')!.headers).toEqual(['Item', 'Code']);
  });
  it('finds nothing where there is no table', () => {
    expect(noteTable(new Lines('A | b\nwords'), 0, 'x')).toBeUndefined();
    expect(noteTable(new Lines(''), 0, 'x')).toBeUndefined();
  });
});

describe('words of a document', () => {
  const blocks = ['Call the bakery', '', 'before noon'].map((text) => ({ text, locked: false })) as Block[];
  it('are those chosen, or the paragraph at the cursor', () => {
    expect(chosenWords(blocks, { start: 0, end: 0, from: 5, to: 5 })).toBe('Call the bakery');
    expect(chosenWords(blocks, { start: 0, end: 0, from: 5, to: 8 })).toBe('the');
    expect(chosenWords(blocks, { start: 0, end: 2, from: 9, to: 6 })).toBe('bakery\n\nbefore');
  });
  it('stay plain words in a note', () => {
    expect(plainText('# *Now*\r\n1. one\n- two\n\n\nend')).toBe('\\# \\*Now\\*\n\n1\\. one\n\n\\- two\n\nend');
  });
});

describe('Send to and Remind me', () => {
  beforeEach(() => {
    tabs.push({ id: 's', kind: 'tool', title: 'Plan.xlsx', tool: 'data-studio', files: [] });
    activeId.value = 's';
  });
  afterEach(() => {
    tabs.splice(1);
    activeId.value = 'home';
    reminderInput.value = undefined;
    document.body.innerHTML = '';
    vi.restoreAllMocks();
  });
  const file = { name: 'Plan.xlsx', handle: 'opaque', revision: 'rev', bytes: 12, error: null, info: null };
  const open = (props: object) => mount(SendTo, { props, attachTo: document.body, global: { stubs: { teleport: true } } });

  it('offers a reminder for cells and for words, and no document to a document', () => {
    expect(destinations({ table: true, cells: true })).toEqual(['note', 'reminder', 'document']);
    expect(destinations({ text: true, writing: true })).toEqual(['note', 'reminder']);
    expect(destinations({ place: true, writing: true })).toEqual(['note', 'reminder']);
  });
  it('names a task by the words of its cell and asks for the date', async () => {
    const saved: { title: string; text: string; links: string[] }[] = [];
    vi.spyOn(bridge, 'call').mockImplementation(async (name, args) => {
      if (name === 'linkFile') return 'a'.repeat(32) as never;
      const ask = (args as { ask: { act: string; note: (typeof saved)[0] } }).ask;
      if (ask?.act === 'list') return { notes: [], folder: 'Notes', id: 'b' } as never;
      if (ask?.act === 'save') {
        saved.push(ask.note);
        return { ...ask.note, id: 'n1', revision: 'r', modified: 1 } as never;
      }
      return null as never;
    });
    const w = open({ file, sheet: 'Week', cells: 'B7', rows: () => [['Call *Nora* back']] });
    await (w.vm as unknown as { remindMe: () => Promise<void> }).remindMe();
    await flushPromises();
    expect((w.get('[aria-label="Note title"]').element as HTMLInputElement).value).toBe('Call *Nora* back');
    await w.get('form').trigger('submit');
    await flushPromises();
    expect(saved).toHaveLength(1);
    expect(saved[0]!.text).toBe('Call \\*Nora\\* back');
    expect(JSON.parse(saved[0]!.links[0]!)).toMatchObject({ sheet: 'Week', cells: 'B7', id: 'a'.repeat(32) });
    expect(reminderInput.value).toMatchObject({ id: 'n1', key: expect.stringMatching(/^[0-9a-f-]{36}$/) });
  });
  it('keeps the place as the name when a cell holds only a number', async () => {
    vi.spyOn(bridge, 'call').mockResolvedValue({ notes: [], folder: 'Notes', id: 'b' } as never);
    const w = open({ file, sheet: 'Week', cells: 'B7', rows: () => [['42']] });
    await (w.vm as unknown as { remindMe: () => Promise<void> }).remindMe();
    await flushPromises();
    expect((w.get('[aria-label="Note title"]').element as HTMLInputElement).value).toContain('Plan.xlsx');
  });
  it('sets another reminder in a note that has one, with the words that were chosen', async () => {
    const old = { id: 'n1', title: 'Shop', text: '', modified: 0, revision: 'r', tags: [], pinned: false, links: [] };
    vi.spyOn(bridge, 'call').mockImplementation(async (name, input) => {
      if (name === 'linkFile') return 'a'.repeat(32) as never;
      const ask = (input as { ask: { act: string; note?: object } }).ask;
      if (ask.act === 'list') return { notes: [old], folder: 'Notes', id: 'b' } as never;
      return { ...old, ...ask.note } as never;
    });
    const w = open({ file, sheet: 'Week', cells: 'B7', rows: () => [['Order flour']] });
    await (w.vm as unknown as { remindMe: () => Promise<void> }).remindMe();
    await flushPromises();
    await w.get('select').setValue('n1');
    await w.get('form').trigger('submit');
    await flushPromises();
    expect(reminderInput.value).toMatchObject({ id: 'n1', task: 'Order flour' });

    const first = { ...reminder, id: 'first', title: 'Shop' };
    alerts.value = [first];
    const window = mount(NoteReminder, {
      props: { note: old, save: async () => true },
      global: { stubs: { teleport: true, DueList: true } },
    });
    await (window.vm as unknown as { open: (key?: string, task?: string) => Promise<void> }).open(undefined, 'Order flour');
    await flushPromises();
    expect((window.get('[aria-label="Reminder title"]').element as HTMLInputElement).value).toBe('Order flour');
    const kept: Reminder[] = [];
    vi.spyOn(bridge, 'call').mockImplementation(async (_, input) => {
      const ask = (input as { ask: { act: string; reminder?: Reminder } }).ask;
      if (ask.act === 'save') kept.push(ask.reminder!);
      return (ask.reminder ?? []) as never;
    });
    await window.get('form').trigger('submit');
    await flushPromises();
    expect(kept).toMatchObject([{ title: 'Order flour', note: 'n1', id: expect.stringMatching(/^place-/) }]);
    // Both are shown, and the reminder of the note itself is still the one that its own button changes.
    alerts.value = [...kept, first];
    await flushPromises();
    expect(window.findAll('.remind button').map((b) => b.text())).toEqual([
      expect.stringContaining('Once'),
      expect.stringContaining('Order flour'),
    ]);
    alerts.value = [];
  });
  it.each([
    ['missing', 'Plan.csv was moved or deleted'],
    ['changed', 'Plan.csv has changed'],
  ])('says why a reminder opens its note and not its file: %s', async (status, words) => {
    const key = '01234567-89ab-cdef-0123-456789abcdef';
    const place = { version: 1, id: 'a'.repeat(32), key, name: 'Plan.csv', page: 1 };
    vi.spyOn(bridge, 'call').mockImplementation(async (command) =>
      command === 'placeStatus' ? (status as never) : ({ id: 'n1', links: [JSON.stringify(place)] } as never),
    );
    alerts.value = [{ ...reminder, state: 'due', place: key, shown: ['2026-01-05'] }];
    const list = mount(DueList);
    await list.findAll('button')[0]!.trigger('click');
    await flushPromises();
    expect(notices.at(-1)).toMatchObject({ title: words, tone: 'error' });
    alerts.value = [];
    list.unmount();
  });
  it('shows a price with its decimals and does not shorten the name of a version', () => {
    const read = asWritten([
      ['Price', 'Version', 'Weight', 'Tool'],
      ['12.50', '1.9', '1.25', '1.10'],
      ['3.00', '1.10', '2.5', '1.10.2'],
      ['007', '2', '', ''],
      ['12.5', '', '', ''],
    ]);
    // A sum must count a price that was written with fewer decimals than its neighbours.
    expect(read('12.5', 0)).toEqual({ kind: 'number', value: '12.5' });
    expect(read('1.10', 3)).toEqual({ kind: 'text', value: '1.10' });
    expect(read('12.50', 0)).toEqual({ kind: 'number', value: '12.50', style: { format: 'number', decimals: 2 } });
    expect(read('007', 0)).toMatchObject({ kind: 'text' });
    expect(read('1.10', 1)).toEqual({ kind: 'text', value: '1.10' });
    expect(read('2', 1)).toMatchObject({ kind: 'number' });
    expect(read('1.25', 2)).toEqual({ kind: 'number', value: '1.25' });
  });
  it('looks for a table only when the choices are shown, and opens it as a sheet', async () => {
    const findTable = vi.fn(() => noteTable(new Lines('| A | B |\n|---|---|\n| 1 | 02 |'), 0, 'Week'));
    const w = open({ title: 'Week', markdown: () => 'x', findTable });
    expect(findTable).not.toHaveBeenCalled();
    await w.get('button[aria-label="Send to"]').trigger('click');
    const sheet = w.findAll('button').find((b) => b.text().startsWith('Spreadsheet Studio'))!;
    expect(sheet.text()).toContain('The table A, B');
    vi.spyOn(bridge, 'call').mockResolvedValue({ ...file, name: 'Untitled.xlsx', handle: 'new' } as never);
    await sheet.trigger('click');
    await flushPromises();
    expect(tabs.at(-1)).toMatchObject({ tool: 'data-studio', files: [{ handle: 'new' }] });
    expect(starting.get('new')?.cells).toEqual([
      ['A', 'B'],
      ['1', '02'],
    ]);
    starting.clear();
  });
  it('opens a very long table of a note to read, because one step could not fill the new workbook', async () => {
    const lines = ['| A | B |', '|---|---|', ...Array.from({ length: 5000 }, (_, i) => `| ${i} | x |`)];
    await openAsNewSheet(noteTable(new Lines(lines.join('\n')), 0, 'Long')!);
    expect(tabs.at(-1)).toMatchObject({ title: 'Long', values: { asSheet: true } });
    expect(reviewedTables.get(activeId.value)?.rows).toHaveLength(5000);
  });
});
