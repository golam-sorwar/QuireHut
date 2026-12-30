import { describe, it, expect } from 'vitest';
import { changeLevel, readTasks, update, taskLine, type Entry, groups } from '@/notes/board/tasks';
import { changeWait, waiting } from '@/notes/board/waiting';
import { readCalendar, writeCalendar } from '@/notes/calendar/ics';
import { note } from './workspace-examples';

const item: Entry = {
  column: 'To do',
  title: 'Kitchen visit',
  date: '2026-03-30',
  time: '13:10',
  priority: 'high',
  repeat: 'weekly',
};
function tasks(text: string) {
  return readTasks({ ...note, text });
}
describe('waiting links within a note', () => {
  const a = '40000000-1111-4499-8511-000000000001';
  const b = '40000000-1111-4499-8511-000000000002';
  const c = '40000000-1111-4499-8511-000000000003';
  it('keeps references separate from ids and ignores inline code examples', () => {
    const text = `- [ ] Read \`example @after:${b} here\` #team @after:${a} @uid:abc`;
    const first = tasks(text)[0]!;
    expect(first).toMatchObject({ title: `Read \`example @after:${b} here\` #team`, after: a, calendarUid: 'abc' });
    expect(first.taskId).toBeUndefined();
    expect(changeWait({ ...note, text }, first, null).text).toBe(text.replace(` @after:${a}`, ''));
    expect(() => taskLine({ ...item, title: `Read @after:${a}` })).toThrow(/Waiting on/);
  });
  it('does not guess between duplicated ids or follow missing, multiple, recurring or circular links', () => {
    for (const [tail, reason] of [
      [`- [ ] Copy @id:${b}`, /repeated/],
      [`- [ ] Copy @id:${a}`, /repeated/],
      [`- [ ] Multiple @id:${b} @id:${c}`, /repeated/],
      [`- [ ] Duplicate @id:${c} @after:${a} @after:${b}`, /link/],
      [`- [ ] Circular @id:${c} @after:${a}`, /cycle/],
      [`- [ ] Repeating 2027-04-01 @weekly @id:${c}`, /repeats/],
      [`- [ ] Missing`, /missing/],
    ] as const) {
      const rows = tasks(`- [ ] One @id:${a} @after:${b}\n- [ ] Two @id:${b} @after:${c}\n${tail}`);
      expect(waiting(rows).labels.get(rows[0]!.key)).toMatch(reason);
    }
  });
  it('refuses self, copied, stale and cross-note targets and preserves ids on replacement', () => {
    const text = `- [ ] A @id:${a} @after:${b}\r\n- [ ] B @id:${b}\n- [ ] C @id:${c}`;
    const file = { ...note, text };
    const rows = readTasks(file),
      from = rows[0]!,
      to = rows[2]!;
    expect(changeWait(file, from, to).text).toBe(text.replace('@after:' + b, '@after:' + c));
    expect(() => changeWait(file, from, from)).toThrow(/itself/);
    expect(() => changeWait(file, from, { ...to, note: 'other' })).toThrow(/changed/);
    expect(() => changeWait(file, from, { ...to, revision: 'other' })).toThrow(/changed/);
    expect(() => changeWait({ ...file, text: text + `\n- [x] Copy @id:${c}` }, from, to)).toThrow(/repeated/);
  });
});
describe('planning in Markdown', () => {
  it('reads real tasks, nested items, dates and priorities without treating code samples as tasks', () => {
    const all = tasks(
      '# Trip\n- [ ] Meet the group 2026-03-30 14:30 !high @doing\n  + [x] Lunch\n  + [ ] Walk\n\n```md\n- [ ] Example\n```\n1. [ ] Closing remarks\n',
    );
    expect(all).toHaveLength(4);
    expect(all[0]).toMatchObject({
      title: 'Meet the group',
      date: '2026-03-30',
      time: '14:30',
      priority: 'high',
      column: 'Doing',
      total: 2,
      completed: 1,
    });
    expect(all[1]).toMatchObject({ title: 'Lunch', column: 'Done', depth: 1 });
    expect(all[3]).toMatchObject({ title: 'Closing remarks', date: '', column: 'To do', depth: 0 });
  });
  it('updates only the chosen checkbox, preserving duplicate tasks, line endings and the rest of the note', () => {
    const text = 'Before\r\n* [ ] Review 2026-03-30\r\n* [ ] Review 2026-03-30\r\nAfter';
    const task = tasks(text)[1]!;
    expect(update({ ...note, text }, task, { column: 'Done' }).text).toBe(text.replace('30\r\n* [ ]', '30\r\n* [x]'));
    expect(() => update({ ...note, text, revision: 'changed' }, task, { column: 'Doing' })).toThrow();
    expect(() => update({ ...note, text: 'outside' }, task, { date: '2026-03-31' })).toThrow();
  });
  it('moves a task and changes its date without replacing other words or losing indentation', () => {
    const text = '  - [ ] Review **all** totals 2026-03-30 14:30 !high';
    const moved = update({ ...note, text }, tasks(text)[0]!, { date: '2026-04-04', column: 'Doing' });
    expect(moved.text).toBe('  - [ ] Review **all** totals 2026-04-04 14:30 !high @doing');
    expect(readTasks(moved)[0]).toMatchObject({ date: '2026-04-04', column: 'Doing' });
  });
  it('changes one level with the whole subtree, preserving task markers, progress and mixed line endings', () => {
    const child = '* [ ] Call 2026-03-30 14:30 @weekly @id:40000000-1111-4499-8511-000000000002';
    const branch = `${child}\r\n  + [X] Prepare @uid:meeting@example.test\n    - [ ] Keep **this**  `;
    const before = '# Plan\n- [ ] First\r\n  - [x] Ready\r\n';
    const after = '\r\n- [ ] Last';
    const original = { ...note, text: before + branch + after };
    const moved = changeLevel(original, readTasks(original)[2]!, 'demote');
    expect(moved.text).toBe(
      before + `  ${child}\r\n    + [X] Prepare @uid:meeting@example.test\n      - [ ] Keep **this**  ` + after,
    );
    const rows = readTasks(moved);
    expect(rows.map((t) => t.depth)).toEqual([0, 1, 1, 2, 3, 0]);
    expect(rows[0]).toMatchObject({ total: 2, completed: 1 });
    expect(rows[2]).toMatchObject({ total: 1, completed: 1, taskId: '40000000-1111-4499-8511-000000000002' });
    expect(changeLevel(moved, rows[2]!, 'promote')).toEqual(original);
  });
  it('aligns under an existing numbered task without renumbering or changing the spacing within the branch', () => {
    const text = '1. [ ] First\n   - [ ] Child\n- [ ] Another\n  - [ ] Grandchild';
    const moved = changeLevel({ ...note, text }, tasks(text)[2]!, 'demote');
    expect(moved.text).toBe('1. [ ] First\n   - [ ] Child\n   - [ ] Another\n     - [ ] Grandchild');
    expect(changeLevel(moved, readTasks(moved)[2]!, 'promote').text).toBe(text);
  });
  it('requires an unchanged note, a clear parent and an uninterrupted checklist', () => {
    const text = '- [ ] Parent\n- [ ] Child';
    const child = tasks(text)[1]!;
    for (const changed of [{ id: 'other' }, { revision: 'other' }, { text: text + ' changed' }])
      expect(() => changeLevel({ ...note, text, ...changed }, child, 'demote')).toThrow(/changed/);
    for (const [body, index, move] of [
      [text, 0, 'demote'],
      [text, 1, 'promote'],
      ['- [ ] Parent\n  - [ ] First\n  - [ ] Sibling', 1, 'promote'],
      ['- [ ] Parent\n  - [ ] First', 1, 'demote'],
      ['- [ ] Parent\n# Another list\n- [ ] Child', 1, 'demote'],
      ['- [ ] Parent\n```\n- [ ] Example\n```\n  - [ ] Child', 1, 'promote'],
      ['- [ ] Parent\n    - [ ] First\n  - [ ] Uneven', 2, 'demote'],
      ['- [ ] Parent\n  - [ ] First\n\t- [ ] Unclear', 1, 'promote'],
      [text + '\n  Keep this paragraph', 1, 'demote'],
      [text + '\n  - [ ] First\n\t- [ ] Ambiguous', 1, 'demote'],
      [text + '\n - [ ] Too close', 1, 'demote'],
      [text + '\n    - [ ] First\n  - [ ] Uneven', 1, 'demote'],
      [text + '\nText\n  - [ ] Descendant', 1, 'demote'],
    ] as const) {
      expect(() => changeLevel({ ...note, text: body }, tasks(body)[index]!, move), body).toThrow();
    }
  });
  it('refuses a copied reminder id in the branch but not duplicate words', () => {
    const line = '- [ ] Same @id:40000000-1111-4499-8511-000000000002';
    const text = `${line}\n- [ ] Other\n  ${line}`;
    expect(() => changeLevel({ ...note, text }, tasks(text)[1]!, 'demote')).toThrow(/id/);
    const plain = '- [ ] Same\n- [ ] Same';
    expect(changeLevel({ ...note, text: plain }, tasks(plain)[1]!, 'demote').text).toBe('- [ ] Same\n  - [ ] Same');
  });
  it('marks a recurring item done and creates the next open occurrence without losing its monthly anchor', () => {
    const text = '- [ ] Meeting 2024-01-31 @monthly';
    const february = update({ ...note, text }, tasks(text)[0]!, { column: 'Done' });
    expect(february.text).toContain('- [x] Meeting 2024-01-31');
    const next = readTasks(february)[1]!;
    expect(next).toMatchObject({ date: '2024-02-29', column: 'To do', repeat: 'monthly' });
    expect(readTasks(update(february, next, { column: 'Done' }))[2]).toMatchObject({ date: '2024-03-31' });
  });
  it('groups only open dated tasks and excludes completed and undated notes', () => {
    const all = tasks(
      '- [ ] Over 2026-03-28\n- [ ] Now 2026-03-30\n- [ ] Tomorrow 2026-03-31\n- [ ] Later 2026-04-01\n- [x] Old 2026-03-28\n- [ ] No date',
    );
    expect(groups(all, '2026-03-30').map((g) => g.tasks.map((t) => t.title))).toEqual([
      ['Over'],
      ['Now'],
      ['Tomorrow'],
      ['Later'],
    ]);
  });
  it('keeps task titles on one line and rejects a bad date or time', () => {
    expect(() => taskLine({ ...item, title: 'Title\n- [ ] Unwanted' })).toThrow();
    expect(() => taskLine({ ...item, date: '2026-02-29' })).toThrow();
    expect(() => taskLine({ ...item, time: '28:45' })).toThrow();
    expect(tasks(taskLine(item))[0]).toMatchObject(item);
  });
});
describe('calendar files', () => {
  it('exports open dated tasks, folds utf8 lines and round trips punctuation and repeats', () => {
    const escaped = { ...item, title: 'Review; café, room 3 ' + '🏠'.repeat(48) };
    const serialized = writeCalendar(tasks(taskLine(escaped) + '\n- [x] Complete 2026-05-01\n- [ ] Undated'));
    expect(serialized.startsWith('BEGIN:VCALENDAR\r\nVERSION:2.0\r\n')).toBe(true);
    const zone = Intl.DateTimeFormat().resolvedOptions().timeZone;
    expect(serialized).toContain(zone === 'UTC' ? 'DTSTART:20260330T131000Z' : `DTSTART;TZID=${zone}:20260330T131000`);
    expect(serialized).toContain('RRULE:FREQ=WEEKLY');
    expect(serialized).toContain('SUMMARY:Review\\; café\\, room 3');
    expect(serialized).not.toContain('Complete');
    for (const line of serialized.split('\r\n')) expect(new TextEncoder().encode(line).length).toBeLessThanOrEqual(75);
    expect(readCalendar(serialized)).toMatchObject({ items: [escaped], skipped: 0 });
  });
  it('imports all-day events and due tasks while skipping unsupported recurring rules, broken dates and closed tasks', () => {
    const result = readCalendar(
      [
        'BEGIN:VCALENDAR',
        'VERSION:2.0',
        'BEGIN:VEVENT',
        'DTSTART;VALUE=DATE:20260611',
        'SUMMARY:Bring the ',
        ' forms\\, too',
        'END:VEVENT',
        'BEGIN:VTODO',
        'DUE:20260612T150000',
        'SUMMARY:Read plans',
        'END:VTODO',
        'BEGIN:VEVENT',
        'DTSTART:20260231',
        'SUMMARY:Invalid',
        'END:VEVENT',
        'BEGIN:VTODO',
        'DUE:20260612',
        'STATUS:COMPLETED',
        'SUMMARY:Already done',
        'END:VTODO',
        'BEGIN:VEVENT',
        'SUMMARY:No limits',
        'DTSTART:20260613',
        'RRULE:FREQ=DAILY;COUNT=4',
        'END:VEVENT',
        'END:VCALENDAR',
      ].join('\n'),
    );
    expect(result.items).toMatchObject([
      { title: 'Bring the forms, too', date: '2026-06-11', time: '' },
      { title: 'Read plans', date: '2026-06-12', time: '15:00' },
    ]);
    expect(result.skipped).toBe(3);
    expect(() => readCalendar('anything')).toThrow();
  });
});
