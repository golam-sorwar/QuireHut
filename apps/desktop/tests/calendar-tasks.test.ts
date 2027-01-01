import { expect, it, vi } from 'vitest';
import { mount, flushPromises } from '@vue/test-utils';
import TaskCalendar from '@/notes/calendar/TaskCalendar.vue';
import { readCalendar, writeCalendar } from '@/notes/calendar/ics';
import { readTasks, taskLine } from '@/notes/board/tasks';

const tasks = (text: string) => readTasks({ id: 'a', revision: 'r', title: 'Plan', text });
const calendar = (...events: string[]) => ['BEGIN:VCALENDAR', ...events, 'END:VCALENDAR'].join('\r\n');
const event = (fields: string, start = 'DTSTART;VALUE=DATE:20260105') =>
  ['BEGIN:VEVENT', 'UID:meeting@example.test', 'SUMMARY:Meeting', start, fields, 'END:VEVENT'].join('\r\n');

it('uses an agenda for narrow weeks without dropping the date and task controls', async () => {
  vi.stubGlobal(
    'ResizeObserver',
    class {
      constructor(private resize: (entries: { contentRect: { width: number } }[]) => void) {}
      observe() {
        this.resize([{ contentRect: { width: 450 } }]);
      }
      disconnect() {}
    },
  );
  try {
    const app = mount(TaskCalendar, {
      props: { period: 'Week', now: '2026-01-05', tasks: tasks('- [ ] Visit 2026-01-05 09:00') },
    });
    await flushPromises();
    expect(app.findAll('.agenda .day')).toHaveLength(7);
    await app.get('.agenda .event').trigger('click');
    expect(app.emitted('edit')?.[0]?.[0]).toMatchObject({ title: 'Visit' });
    await app.get('[aria-label="Add task on 2026-01-06"]').trigger('click');
    expect(app.emitted('create')).toEqual([['2026-01-06']]);
    app.unmount();
  } finally {
    vi.unstubAllGlobals();
  }
});

it('imports just the selected weekdays and counts exceptions before expanding a limited series', () => {
  const text = calendar(event('RRULE:FREQ=WEEKLY;BYDAY=MO,WE;INTERVAL=2;COUNT=5\nEXDATE;VALUE=DATE:20260107,20260121'));
  const { items, skipped } = readCalendar(text);
  expect(skipped).toBe(0);
  expect(items.map((item) => item.date)).toEqual(['2026-01-05', '2026-01-19', '2026-02-02']);
  expect(items.every((item) => item.repeat === 'once')).toBe(true);
  const saved = tasks(items.map((item) => taskLine(item)).join('\n'));
  for (let run = 0; run < 2; run++) expect(readCalendar(text, saved)).toMatchObject({ items: [], existing: 3, conflicts: [] });
  expect(readCalendar(text.replace('Meeting', 'Briefing'), saved)).toMatchObject({
    items: [],
    conflicts: ['Briefing', 'Briefing', 'Briefing'],
  });
});

it('uses inclusive UNTIL and skips months without the requested date instead of moving it', () => {
  const text = calendar(event('RRULE:UNTIL=20260531;FREQ=MONTHLY', 'DTSTART;VALUE=DATE:20260131'));
  expect(readCalendar(text).items.map((x) => x.date)).toEqual(['2026-01-31', '2026-03-31', '2026-05-31']);
});

it('offers reviewed updates only for a unique open imported task, preserving its column', () => {
  const text = calendar(event('PRIORITY:1'));
  const line = '- [ ] Earlier 2026-01-06 @doing @uid:meeting@example.test';
  expect(readCalendar(text, tasks(line)).updates).toMatchObject([
    { task: { line }, replacement: '- [ ] Meeting 2026-01-05 !high @doing @uid:meeting@example.test' },
  ]);
  for (const ambiguous of [line + '\n' + line, line.replace('[ ]', '[x]'), line + ' @uid:copy', line + '  ']) {
    expect(readCalendar(text, tasks(ambiguous))).toMatchObject({ items: [], updates: [], conflicts: ['Meeting'] });
  }
});

it('reserves both ids of a hand-edited task instead of adding a second copy or exporting an arbitrary id', () => {
  const known = tasks('- [ ] Earlier 2026-01-06 @uid:copy @uid:meeting@example.test');
  for (const id of ['copy', 'meeting@example.test']) {
    expect(readCalendar(calendar(event('').replace('meeting@example.test', id)), known)).toMatchObject({
      items: [],
      updates: [],
      conflicts: ['Meeting'],
    });
  }
  expect(() => writeCalendar(known)).toThrow(/id/);
});

it('refuses to stack a finite and an indefinite series of the same id on top of each other', () => {
  const finite = calendar(event('RRULE:FREQ=DAILY;COUNT=2'));
  const repeat = calendar(event('RRULE:FREQ=DAILY'));
  for (const [old, replacement] of [
    [finite, repeat],
    [repeat, finite],
  ] as const) {
    const known = tasks(
      readCalendar(old)
        .items.map((item) => taskLine(item))
        .join('\n'),
    );
    const result = readCalendar(replacement, known);
    expect(result).toMatchObject({ items: [], updates: [] });
    expect(result.conflicts.length).toBeGreaterThan(0);
  }
});

it('keeps a repeating task and its separate dates out of the same import and export in either order', () => {
  const master = event('RRULE:FREQ=DAILY');
  const occurrence = event('').replace('UID:meeting', 'UID:20260105.meeting');
  const other = event('').replace('UID:meeting', 'UID:other');
  for (const pair of [
    [master, occurrence],
    [occurrence, master],
  ]) {
    const text = calendar(...pair, other);
    const result = readCalendar(text);
    expect(result.items.map((item) => item.calendarUid)).toEqual(['other@example.test']);
    expect(result.conflicts).toEqual(['Meeting', 'Meeting']);
    const saved = tasks(pair.map((part) => taskLine(readCalendar(calendar(part)).items[0]!)).join('\n'));
    expect(() => writeCalendar(saved)).toThrow(/series|dates/i);
  }
});

it('does not offer to change a master when its separate dates are also in the preview', () => {
  const old = tasks('- [ ] Earlier 2026-01-06 @daily @uid:meeting@example.test');
  const text = calendar(event('RRULE:FREQ=DAILY'), event('').replace('UID:meeting', 'UID:20260105.meeting'));
  expect(readCalendar(text, old)).toMatchObject({ items: [], updates: [], conflicts: ['Meeting', 'Meeting'] });
});

it('keeps the original day when a monthly task is exported in a short month', () => {
  const text = writeCalendar(tasks('- [ ] Books 2026-02-28 @monthly:30'));
  expect(text).toContain('RRULE:FREQ=MONTHLY;BYMONTHDAY=30,-1;BYSETPOS=1');
  const imported = readCalendar(text);
  expect(imported.skipped).toBe(0);
  expect(taskLine(imported.items[0]!)).toContain('2026-02-28 @monthly:30');
  expect(readCalendar(text.replace('20260228', '20260227'))).toMatchObject({ items: [], skipped: 1 });
});

it('converts every local start independently when Dublin clocks advance', () => {
  const text = calendar(event('RRULE:FREQ=DAILY;UNTIL=20260330T080000Z', 'DTSTART;TZID=Europe/Dublin:20260328T090000'));
  const expected = ['2026-03-28T09:00Z', '2026-03-29T08:00Z', '2026-03-30T08:00Z'];
  expect(readCalendar(text).items.map((x) => new Date(`${x.date}T${x.time}`).toISOString())).toEqual(
    expected.map((x) => new Date(x).toISOString()),
  );
});

it.each([
  'RRULE:FREQ=DAILY;COUNT=2;UNTIL=20261231',
  'RRULE:FREQ=DAILY;COUNT=900000000',
  'RRULE:FREQ=DAILY;COUNT=0',
  'RRULE:FREQ=MONTHLY;BYDAY=-1SU;COUNT=2',
  'RRULE:FREQ=WEEKLY;INTERVAL=2',
  'RRULE:FREQ=DAILY\nEXDATE:20260106',
  'RRULE:FREQ=DAILY\nRRULE:FREQ=WEEKLY',
  'RRULE:FREQ=DAILY;COUNT=3;INTERVAL=0',
  'RRULE:FREQ=DAILY\nEXRULE:FREQ=WEEKLY',
  'RRULE:FREQ=DAILY;COUNT=4\nEXDATE:20260105T090000Z',
])('does not widen or partially import an unsupported series: %s', (fields) => {
  expect(readCalendar(calendar(event(fields)))).toMatchObject({ items: [], skipped: 1 });
});

it('rejects an overridden series as a whole and cannot turn a summary into a schedule', () => {
  expect(readCalendar(calendar(event('RRULE:FREQ=DAILY'), event('RECURRENCE-ID:20260106')))).toMatchObject({
    items: [],
    skipped: 2,
  });
  for (const title of ['Review 2027-01-02', 'Review @monthly:31', 'Review @id:40000000-1111-4499-8511-000000000002']) {
    expect(readCalendar(calendar(event('')).replace('Meeting', title)).items).toHaveLength(0);
  }
});

it('keeps the UID through a move, preserves date-only starts and exports a timed start in the chosen zone', () => {
  const line = '- [ ] Visit 2026-03-28 09:00 @id:40000000-1111-4499-8511-000000000002';
  const uid = (text: string) => writeCalendar(tasks(text)).match(/UID:(.*)\r/)?.[1];
  expect(uid(line)).toBe(uid('Title\n' + line.replace('Visit', 'Check')));
  expect(writeCalendar(tasks(line), () => 'Europe/Dublin')).toContain('DTSTART;TZID=Europe/Dublin:20260328T090000');
  expect(writeCalendar(tasks(line), () => 'UTC')).toContain('DTSTART:20260328T090000Z');
  expect(writeCalendar(tasks(line.replace(' 09:00', '')))).toContain('DTSTART;VALUE=DATE:20260328');
  expect(() => writeCalendar(tasks(line + '\n' + line))).toThrow(/copy|same/i);
});

it('exports an action that was carried into another note once, and refuses one that says something else there', () => {
  const line = '- [ ] Visit 2026-03-28 09:00 @id:40000000-1111-4499-8511-000000000002';
  const next = (text: string) => tasks(text).map((t) => ({ ...t, note: 'next' }));
  const events = (text: string) => text.match(/BEGIN:VEVENT/g)?.length;
  expect(events(writeCalendar([...tasks(line), ...next(line)]))).toBe(1);
  expect(() => writeCalendar([...tasks(line), ...next(line + '\n' + line)])).toThrow(/copies/);
  expect(() => writeCalendar([...tasks(line), ...next(line.replace('09:00', '10:00'))])).toThrow(/copies/);
  const zone = (t: { note: string }) => (t.note === 'next' ? 'UTC' : 'Europe/Dublin');
  expect(() => writeCalendar([...tasks(line), ...next(line)], zone)).toThrow(/copies/);
});
