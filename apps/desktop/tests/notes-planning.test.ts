import { mount, flushPromises, enableAutoUnmount } from '@vue/test-utils';
import { vi, expect, it, beforeEach, afterEach } from 'vitest';
import { note, reminder } from './workspace-examples';
import Planner from '@/notes/board/Planner.vue';
import { readTasks } from '@/notes/board/tasks';
import { alerts } from '@/notes/reminders/schedule';
const send = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call: send }));
enableAutoUnmount(afterEach);
let source = { ...note };
beforeEach(() => {
  source = { ...note, text: 'Not a task\n- [ ] Print group list 2026-03-30 !high\n- [ ] Move chairs 2026-03-29' };
  send.mockReset();
  send.mockImplementation(async (name, { ask, kind }) => {
    if (name === 'markdown') {
      if (ask.act === 'new')
        return {
          session: crypto.randomUUID(),
          text: ask.text,
          frame: { state: { lineEnd: '\n' }, parts: [], headings: [], diagnostics: [], meta: [] },
        };
      return undefined;
    }
    if (name === 'pickFiles') return [{ name: 'Courses.ics', handle: 'calendar' }];
    if (name === 'pickSave') return { grant: 'choice' };
    if (name === 'reminders') return ask.act === 'list' ? alerts.value : ask.reminder;
    if (kind === 'calendar.read')
      return 'BEGIN:VCALENDAR\nVERSION:2.0\nBEGIN:VEVENT\nSUMMARY:Lunch\nDTSTART:20260611T123000\nEND:VEVENT\nEND:VCALENDAR';
    if (kind === 'calendar.write') return true;
    if (ask.act === 'list') return { notes: [{ ...source, text: 'Not a task' }], deleted: [] };
    if (ask.act === 'read') return { ...source };
    if (ask.act === 'save') {
      if (ask.note.id && ask.note.revision !== source.revision) throw new Error('conflict');
      source = { ...ask.note, revision: source.revision + '1' };
      return source;
    }
    throw new Error('Unexpected request');
  });
});
async function setup(view: 'Board' | 'Calendar' | 'Today' = 'Board') {
  const wrapper = mount(Planner, {
    props: { view, search: '', priority: '', beside: true, period: 'Month' },
    attachTo: document.body,
    global: { stubs: { teleport: true } },
  });
  await flushPromises();
  return wrapper;
}
it('waits on the chosen duplicate in one save, follows its id and removes the link with Undo', async () => {
  const original = 'Before\r\n- [ ] Plan\r\n  + [ ] Plan\n- [ ] Send #mail\r\nAfter';
  source.text = original;
  const app = await setup();
  await app.get('[aria-label="Send #mail"]').trigger('click');
  const pick = app.get('[aria-label="Waiting on"]');
  const options = pick.findAll('option');
  expect(options.map((o) => o.text())).toEqual(['No task', '1. Plan', '2. Plan']);
  await pick.setValue(options[2]!.attributes('value'));
  await app.get('form').trigger('submit');
  await flushPromises();
  const [, target, task] = readTasks(source);
  expect(target!.taskId).toBeTruthy();
  expect(task!.taskId).toBeTruthy();
  expect(task!.taskId).not.toBe(target!.taskId);
  expect(task!.after).toBe(target!.taskId);
  expect(source.text).toBe(
    original
      .replace('  + [ ] Plan', '  + [ ] Plan @id:' + target!.taskId)
      .replace('Send #mail', `Send #mail @id:${task!.taskId} @after:${target!.taskId}`),
  );
  expect(send.mock.calls.filter(([, p]) => p.ask?.act === 'save')).toHaveLength(1);
  expect(app.text()).toContain('Waiting on: Plan');
  await app.vm.undo();
  expect(source.text).toBe(original);
  await app.vm.redo();
  source = { ...source, text: source.text.replace('+ [ ] Plan', '+ [x] Renamed'), revision: 'outside' };
  await app.vm.refresh();
  expect(app.text()).toContain('Ready: Renamed is done');
  const linked = source.text;
  await app.get('[aria-label="Send #mail"]').trigger('click');
  await app.get('[aria-label="Waiting on"]').setValue('remove');
  await app.get('form').trigger('submit');
  await flushPromises();
  expect(source.text).toBe(linked.replace(' @after:' + target!.taskId, ''));
  await app.vm.undo();
  expect(source.text).toBe(linked);
});
it('rejects indirect cycles and never retargets an edit after a revision change', async () => {
  const a = '40000000-1111-4499-8511-000000000001';
  const b = '40000000-1111-4499-8511-000000000002';
  const c = '40000000-1111-4499-8511-000000000003';
  source.text = `- [ ] Start @id:${a} @after:${b}\n- [ ] Middle @id:${b} @after:${c}\n- [ ] End @id:${c}`;
  const app = await setup();
  await app.get('[aria-label="End"]').trigger('click');
  await app.get('[aria-label="Waiting on"]').setValue(readTasks(source)[0]!.key);
  await app.get('form').trigger('submit');
  await flushPromises();
  expect(app.get('form [role="alert"]').text()).toMatch(/cycle|itself/i);
  source = { ...source, text: source.text.replace('Start', 'Other'), revision: 'external' };
  await app.get('form').trigger('submit');
  await flushPromises();
  expect(app.get('form [role="alert"]').text()).toMatch(/changed/i);
  expect(send.mock.calls.some(([, p]) => p.ask?.act === 'save')).toBe(false);
});
it('shows a missing target as unresolved even beside an identically named replacement and allows removal', async () => {
  const ref = ' @after:40000000-1111-4499-8511-000000000001';
  source.text = '- [ ] Plan\n- [ ] Send @id:40000000-1111-4499-8511-000000000002' + ref;
  const app = await setup();
  expect(app.text()).toMatch(/Unresolved.*missing/i);
  await app.get('[aria-label="Send"]').trigger('click');
  await app.get('[aria-label="Waiting on"]').setValue('remove');
  await app.get('form').trigger('submit');
  await flushPromises();
  expect(source.text).not.toContain('@after:');
  expect(app.text()).not.toContain('Unresolved');
});
it('neither changes a linked reminder nor undoes an id that has since acquired a reminder', async () => {
  const id = '40000000-1111-4499-8511-000000000002';
  source.text = `- [ ] First 2027-01-31 @id:${id}\n- [ ] Second`;
  alerts.value = [{ ...reminder, title: 'First', repeat: 'once', id: 'task-line-' + id, state: 'done' }];
  try {
    const app = await setup();
    await app.get('[aria-label="First"]').trigger('click');
    await app.get('[aria-label="Waiting on"]').setValue(readTasks(source)[1]!.key);
    await app.get('form').trigger('submit');
    await flushPromises();
    const linked = source.text;
    expect(linked).toContain('@after:');
    await app.vm.undo();
    await app.vm.redo();
    expect(source.text).toBe(linked);
    alerts.value.push({ ...reminder, id: 'task-line-' + readTasks(source)[1]!.taskId, title: 'Second' });
    await app.vm.undo();
    expect(app.get('[role="alert"]').text()).toMatch(/reminder could lose/i);
    expect(source.text).toBe(linked);
    expect(send.mock.calls.some(([name, p]) => name === 'reminders' && p.ask.act !== 'list')).toBe(false);
    expect(alerts.value[0]?.state).toBe('done');
  } finally {
    alerts.value = [];
  }
});
it('moves a card by keyboard, marks its own Markdown line and undoes the last move', async () => {
  const app = await setup();
  await app.get('[aria-label="Print group list"]').trigger('keydown', { key: 'ArrowRight' });
  await flushPromises();
  expect(source.text).toContain('!high @doing');
  await app.get('[aria-label="Print group list"]').trigger('keydown', { key: 'ArrowRight' });
  await flushPromises();
  expect(source.text).toContain('- [x] Print group list 2026-03-30 !high');
  await app.get('[aria-label="Undo task change"]').trigger('click');
  await flushPromises();
  expect(source.text).toBe('Not a task\n- [ ] Print group list 2026-03-30 !high @doing\n- [ ] Move chairs 2026-03-29');
});
it('moves a whole branch from the board menu, keeps focus and undoes it as one edit', async () => {
  const original = '- [ ] Plan\n- [ ] Visit\n  - [x] Pack';
  source.text = original;
  const app = await setup();
  const visit = () => app.get('[aria-label="Visit"]');
  await visit().trigger('keydown', { key: 'ContextMenu' });
  await app.get('[aria-label="Make subtask of Plan"]').trigger('click');
  await flushPromises();
  expect(source.text).toBe('- [ ] Plan\n  - [ ] Visit\n    - [x] Pack');
  expect(document.activeElement).toBe(visit().element);
  await visit().trigger('contextmenu');
  await app.get('[aria-label="Promote task"]').trigger('click');
  await flushPromises();
  expect(source.text).toBe(original);
  await app.get('[aria-label="Undo task change"]').trigger('click');
  await flushPromises();
  expect(source.text).toBe('- [ ] Plan\n  - [ ] Visit\n    - [x] Pack');
});
it('does not restart an ended reminder on an open task when undoing or redoing indentation', async () => {
  const id = '40000000-1111-4499-8511-000000000002';
  const original = `- [ ] Plan\n- [ ] Bring forms 2027-01-31 @monthly @id:${id}`;
  source.text = original;
  alerts.value = [{ ...reminder, id: 'task-line-' + id, state: 'done' }];
  try {
    const app = await setup();
    await app.get('[aria-label="Bring forms"]').trigger('keydown', { key: 'F10', shiftKey: true });
    await app.get('[aria-label="Make subtask of Plan"]').trigger('click');
    await flushPromises();
    await app.vm.undo();
    expect(source.text).toBe(original);
    await app.vm.redo();
    await flushPromises();
    expect(source.text).toBe(original.replace('\n', '\n  '));
    expect(send.mock.calls.some(([name, p]) => name === 'reminders' && p.ask?.act === 'save')).toBe(false);
    expect(alerts.value[0]?.state).toBe('done');
  } finally {
    alerts.value = [];
  }
});
it('never redirects a move to a filtered sibling or saves against an older revision', async () => {
  source.text = '- [ ] Plan A\n- [ ] Hidden\n- [ ] Plan B';
  const app = await setup();
  await app.setProps({ search: 'Plan' });
  await app.get('[aria-label="Plan B"]').trigger('contextmenu');
  expect(app.find('[aria-label="Make subtask of Plan A"]').exists()).toBe(false);
  await app.get('.context-menu').trigger('keydown', { key: 'Escape' });
  await app.setProps({ search: '' });
  await app.get('[aria-label="Plan B"]').trigger('contextmenu');
  source = { ...source, revision: 'external', text: source.text + '\n  - [ ] New' };
  await app.get('[aria-label="Make subtask of Hidden"]').trigger('click');
  await flushPromises();
  expect(send.mock.calls.some(([, p]) => p.ask?.act === 'save')).toBe(false);
  expect(app.get('[role=alert]').text()).toMatch(/changed/);
});
it('refuses to save over an outside change and shows the new task on refresh', async () => {
  const app = await setup();
  source = { ...source, revision: 'outside', text: '- [ ] New outside change 2026-03-30' };
  await app.get('[aria-label="Print group list"]').trigger('keydown', { key: 'ArrowRight' });
  await flushPromises();
  expect(source.text).toContain('New outside change');
  expect(send.mock.calls.some(([, p]) => p.ask?.act === 'save')).toBe(false);
  await app.vm.refresh();
  expect(app.text()).toContain('New outside change');
  expect(app.text()).not.toContain('Print group list');
});
it('shares a task across Today and Calendar, including the month and week', async () => {
  const app = await setup('Today');
  expect(app.text()).toContain('Print group list');
  await app.get('[aria-label="Done · Print group list"]').trigger('click');
  await flushPromises();
  expect(source.text).toContain('- [x] Print group list');
  await app.setProps({ view: 'Calendar' });
  expect(app.findAll('[data-day]').length).toBeGreaterThanOrEqual(28);
  await app.setProps({ period: 'Week' });
  expect(app.findAll('[data-day]')).toHaveLength(7);
});
it('previews a calendar before creating one new note and uses a save grant for export', async () => {
  const app = await setup();
  await app.vm.exportCalendar();
  expect(send).toHaveBeenCalledWith('runTool', {
    kind: 'calendar.write',
    saveGrant: 'choice',
    handles: [],
    params: { text: expect.stringContaining('SUMMARY:Print group list') },
  });
  await app.vm.importCalendar();
  await flushPromises();
  expect(app.text()).toContain('Lunch');
  expect(source.title).toBe(note.title);
  await app.get('form').trigger('submit');
  await flushPromises();
  expect(source.id).toBe('');
  expect(source.text).toContain('- [ ] Lunch 2026-06-11 12:30');
});

it('requires a new calendar preview after an external edit even when importing into a new note', async () => {
  const app = await setup();
  await app.vm.importCalendar();
  await flushPromises();
  source = { ...source, revision: 'external', text: source.text + '\n- [ ] Lunch 2026-06-11 12:30' };
  await app.get('form').trigger('submit');
  await flushPromises();
  expect(app.get('[role=alert]').text()).toMatch(/preview the calendar again/);
  expect(send.mock.calls.some(([, p]) => p.ask?.act === 'save')).toBe(false);
});

it('opens the board from the shared note header and returns to a fresh copy of the changed note', async () => {
  localStorage.setItem('quirehut-studio-layout', JSON.stringify({ 'notes.source': true }));
  const { default: NotesView } = await import('@/views/NotesView.vue');
  const app = mount(NotesView, { attachTo: document.body, props: { id: 'notes' } });
  await flushPromises();
  const button = (name: string) => app.findAll('button').find((b) => b.text() === name)!;
  expect(button('Board')).toBeDefined();
  await button('Board').trigger('click');
  await flushPromises();
  await app.get('[aria-label="Print group list"]').trigger('keydown', { key: 'ArrowRight' });
  await flushPromises();
  await button('Notes').trigger('click');
  await flushPromises();
  expect(app.get('textarea[aria-label="Markdown source"]').element).toHaveProperty('value', source.text);
});
