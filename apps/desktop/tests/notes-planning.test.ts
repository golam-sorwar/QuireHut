import { mount, flushPromises, enableAutoUnmount } from '@vue/test-utils';
import { vi, expect, it, beforeEach, afterEach } from 'vitest';
import { note } from './workspace-examples';
import Planner from '@/notes/board/Planner.vue';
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
