import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils';
import { afterEach, expect, it, vi } from 'vitest';
import { defineComponent, h } from 'vue';
import { clearedHistory, settings } from '@/lib/store';
import { useNotes, type Notes } from '@/notes/list/notes';
import TaskTools from '@/notes/board/TaskTools.vue';
import QuickAdd from '@/notes/board/QuickAdd.vue';
import { readTasks, taskLine, today, type Entry } from '@/notes/board/tasks';
import { taskList } from '@/notes/reminders/lists';
import NotesView from '@/views/NotesView.vue';
import { note } from './workspace-examples';

const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));
const writes = () => call.mock.calls.filter(([, args]) => args?.ask?.act === 'remember');
enableAutoUnmount(afterEach);
afterEach(() => {
  settings.keepRecents = true;
  call.mockReset();
});

it('keeps date-like tags intact in quick entry and previews only real tags', async () => {
  const add = vi.fn(async (_entry: Entry, _notify: boolean) => true);
  const app = mount(QuickAdd, { props: { busy: false, add } });
  const input = app.get('input');
  const title = 'Plan #tomorrow #weekly #team_friday `a #sample here`';
  await input.setValue(title + ' 2099-01-23 !high');
  expect(app.get('#quick-add-found').text()).toContain('Tags: #tomorrow, #weekly, #team_friday');
  await input.trigger('keydown.enter');
  const entry = add.mock.calls[0]![0];
  expect(entry).toMatchObject({ title, repeat: 'once', date: '2099-01-23', priority: 'high' });
  expect(readTasks({ ...note, text: taskLine(entry) })[0]?.tags).toEqual(['#tomorrow', '#weekly', '#team_friday']);
});

it('reapplies a list to the latest task lines across Board and Today, even without notebook preferences', async () => {
  const source = {
    ...note,
    text: `- [ ] Plan #work ${today()} !high\n- [ ] Read #work ${today()}\n- [ ] Other ${today()} !high`,
  };
  let notes: (typeof source)[] = [];
  call.mockImplementation(async (name, args) => {
    if (name !== 'notebook') return;
    if (args.ask.act === 'list') return { notes, deleted: [] };
    if (args.ask.act === 'read') return source;
  });
  const app = mount(NotesView, {
    props: { id: 'lists' },
    attachTo: document.body,
    global: { stubs: { teleport: true } },
  });
  const press = async (label: string) => {
    const button = app.findAll('button').find((b) => b.attributes('aria-label') === label || b.text() === label);
    await button!.trigger('click');
    await flushPromises();
  };
  await flushPromises();
  notes = [source];
  await press('Board');
  await app.get('[aria-label="Task tag"]').setValue('#work');
  await app.get('[aria-label="Task priority"]').setValue('high');
  await press('Smart lists');
  await app.get('[aria-label="Smart list name"]').setValue('Urgent');
  await press('Save smart list');
  await press('Smart lists');
  await press('Clear filters');
  expect(app.findAll('[data-task]')).toHaveLength(3);
  source.text = source.text.replace('Plan #work', 'Plan').replace('Other', 'Changed #work');
  source.revision = 'r2';
  await press('Refresh');
  await press('Today');
  await press('Smart lists');
  await press('Apply smart list Urgent');
  expect(app.findAll('[data-task-row]')).toHaveLength(1);
  expect(app.get('[data-task-row]').text()).toContain('Changed #work');
  expect(writes()).toHaveLength(0);
});

async function setup(searches: string[] = []) {
  let of!: Notes;
  const host = mount(
    defineComponent({
      setup() {
        of = useNotes();
        of.notebookKey.value = 'chosen';
        of.searches.value = searches;
        of.query.value = 'private words';
        return () => h('div');
      },
    }),
  );
  const tools = mount(TaskTools, {
    props: {
      of,
      view: 'Board',
      planner: null,
      groups: { folders: new Map(), tags: new Map() },
      tag: '#school',
      folder: 'Work',
      priority: 'high',
      period: 'Week',
      beside: false,
    },
    attachTo: document.body,
    global: { stubs: { teleport: true } },
  });
  await tools.get('[aria-label="Smart lists"]').trigger('click');
  const save = async (name: string) => {
    await tools.get('[aria-label="Smart list name"]').setValue(name);
    await tools.get('form').trigger('submit');
    await flushPromises();
  };
  return { host, of, tools, save };
}

it('saves only chosen task filters, reopens them and removes them without losing other searches', async () => {
  const original = ['deadline', 'collection:"Term" tag:school', 'task-list:v2:future'];
  const { host, tools, of, save } = await setup(original);
  expect(writes()).toHaveLength(0);
  await save('  Lessons  ');
  const kept = of.searches.value;
  expect(kept).toHaveLength(4);
  expect(kept).not.toContainEqual(expect.stringContaining('private words'));
  expect(writes()).toEqual([['notebook', { ask: { act: 'remember', book: 'chosen', searches: kept } }]]);
  tools.unmount();
  host.unmount();
  const reopened = await setup(kept);
  await reopened.tools.setProps({ folder: '', tag: '', priority: '' });
  await reopened.tools.get('[aria-label="Apply smart list Lessons"]').trigger('click');
  expect(reopened.tools.emitted('update:folder')).toEqual([['Work']]);
  expect(reopened.tools.emitted('update:tag')).toEqual([['#school']]);
  expect(reopened.tools.emitted('update:priority')).toEqual([['high']]);
  await reopened.tools.get('[aria-label="Smart lists"]').trigger('click');
  await reopened.tools.get('[aria-label="Remove smart list Lessons"]').trigger('click');
  await flushPromises();
  expect(writes()).toHaveLength(2);
  expect(writes()[1]).toEqual(['notebook', { ask: { act: 'remember', book: 'chosen', searches: original } }]);
});

it('leaves invalid and future records alone and keeps failed edits open for retry', async () => {
  const other = ['task-list:v2:["Later","","","high"]', 'task-list:v1:example', 'task-list:v1:["A","","","bad"]'];
  for (const raw of other) expect(taskList(raw)).toBeUndefined();
  const original = [...other, 'task-list:v1:["Lessons","","#school",""]'];
  const { tools, of, save } = await setup(original);
  await save('LESSONS');
  expect(tools.get('[role="alert"]').text()).toContain('different name');
  await tools.setProps({ tag: '#' + 'a'.repeat(512) });
  await save('New');
  expect(tools.get('[role="alert"]').text()).toContain('shorter');
  expect(writes()).toHaveLength(0);
  await tools.setProps({ tag: '#work' });
  call.mockRejectedValue(new Error('read only'));
  await save('New');
  expect(tools.get('[role="alert"]').text()).toContain('Couldn’t save');
  expect(of.searches.value).toEqual(original);
  expect(tools.get<HTMLInputElement>('[aria-label="Smart list name"]').element.value).toBe('New');
});

it('forgets temporary lists on a history change and never copies them into saved searches', async () => {
  settings.keepRecents = false;
  const { tools, save, of } = await setup(['deadline']);
  await save('Private');
  await tools.get('[aria-label="Smart lists"]').trigger('click');
  expect(tools.text()).toContain('Private');
  clearedHistory.value++;
  await flushPromises();
  expect(tools.find('[role="dialog"]').exists()).toBe(false);
  await tools.get('[aria-label="Smart lists"]').trigger('click');
  expect(tools.text()).not.toContain('Private');
  expect(of.searches.value).toEqual(['deadline']);
  expect(writes()).toHaveLength(0);
});
