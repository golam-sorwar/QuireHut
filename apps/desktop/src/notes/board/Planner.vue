<script setup lang="ts">
import { computed, ref, shallowRef, nextTick, useTemplateRef } from 'vue';
import type { NoteList } from '../notebook';
import { problem } from '../notebook';
import { call } from '@/lib/bridge';
import AppIcon from '@/components/AppIcon.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import TaskCalendar from '../calendar/TaskCalendar.vue';
import TodayList from '../today/TodayList.vue';
import { writeCalendar, readCalendar } from '../calendar/ics';
import { blank, columns, readTasks, today, shift, taskLine, type Task, type Column, type Entry } from './tasks';
import { folderOf, inside } from '../organize';
import { decodeLink, label } from '../links/place';
import { useTasks } from './notebook';
import QuickAdd from './QuickAdd.vue';
import { remindTask } from '../reminders/tasks';
import { report } from '@/lib/store';
const props = defineProps<{
  view: 'Today' | 'Board' | 'Calendar';
  search: string;
  priority: string;
  folder?: string;
  tag?: string;
  beside: boolean;
  period: 'Month' | 'Week';
}>();
const emit = defineEmits<{ open: [id: string]; listed: [list: NoteList] }>();
const { tasks, notes, error, status, busy, loading, restore, undo, redo, repeatMove, refresh, change, append } = useTasks(
  (book) => emit('listed', book),
);
const now = today();
const byId = computed(() => new Map(notes.value.map((n) => [n.id, n])));
function location(note: string) {
  const place = byId.value
    .get(note)
    ?.links.map(decodeLink)
    .find((p) => !!p);
  return place ? label(place) : '';
}
const filtered = computed(() => {
  const q = props.search.toLowerCase().trim();
  return tasks.value.filter(
    (t) =>
      (!props.tag || byId.value.get(t.note)?.tags.includes(props.tag)) &&
      (!props.folder || inside(folderOf(byId.value.get(t.note)!), props.folder)) &&
      (!props.priority || t.priority === props.priority) &&
      (!q || t.title.toLowerCase().includes(q) || t.source.toLowerCase().includes(q)),
  );
});
const lanes = computed(() => columns.map((name) => ({ name, tasks: filtered.value.filter((t) => t.column === name) })));
const count = computed(() => filtered.value.filter((t) => t.column !== 'Done').length);
const draft = ref<Entry>();
const existing = shallowRef<Task>();
const destination = ref(''),
  children = ref(''),
  issue = ref('');
const imported = shallowRef<ReturnType<typeof readCalendar>>();
const cards = useTemplateRef<HTMLElement>('cards');
const dragged = shallowRef<Task>();
function create(date = now, column: Column = 'To do') {
  existing.value = undefined;
  destination.value = children.value = issue.value = '';
  draft.value = blank(date, column);
}
function edit(task: Task) {
  existing.value = task;
  issue.value = '';
  const { column, title, date, time, priority, repeat } = task;
  draft.value = { column, title, date, time, priority, repeat };
}
async function submit() {
  const item = draft.value;
  if (!item || busy.value) return;
  try {
    const line = taskLine(item);
    const old = existing.value;
    let ok;
    if (old) {
      const fields = Object.entries(item).filter(([k, v]) => old[k as keyof Entry] !== v);
      if (!fields.length) {
        draft.value = undefined;
        return;
      }
      ok = await change(old, Object.fromEntries(fields));
    } else {
      const extra = children.value
        .split(/\r?\n/)
        .map((s) => s.trim())
        .filter(Boolean)
        .map((s) => '  - [ ] ' + s);
      ok = await append(destination.value, item.title.trim(), [line, ...extra].join('\n'));
    }
    if (ok) {
      draft.value = undefined;
      if (old) {
        await nextTick();
        restoreBoardFocus(old.column, old.key, -1, false);
      }
    } else issue.value = error.value;
  } catch (e) {
    issue.value = e instanceof Error ? e.message : problem(e);
  }
}
/** Puts a line into the note Tasks, which comes to be with the first one. */
async function quickAdd(item: Entry, remind: boolean) {
  const target = notes.value.find((n) => n.title.trim().toLowerCase() === 'tasks');
  const saved = await append(target?.id ?? '', 'Tasks', taskLine(item));
  if (!saved) return false;
  const line = remind && readTasks(saved).findLast((t) => t.date === item.date && t.time === item.time);
  if (line) await remindTask(line).catch(report);
  return true;
}
function detail(item: Entry) {
  create();
  draft.value = { ...item };
}
/** Long columns come in parts, so that thousands of cards open as fast as ten. */
const most = ref(100);
function restoreBoardFocus(fromColumn: Column, key: string, laneIndex: number, keepInLane: boolean) {
  if (!keepInLane) {
    const moved = cards.value?.querySelector<HTMLButtonElement>('[data-task="' + key + '"]');
    if (moved) {
      moved.focus();
      return;
    }
  }
  const sourceLane = cards.value?.querySelector<HTMLElement>(`[data-lane="${fromColumn}"]`);
  const selector = keepInLane ? 'input[type="checkbox"]' : 'button[data-task]';
  const remaining = sourceLane?.querySelectorAll<HTMLElement>(selector);
  if (remaining && remaining.length > 0) {
    remaining[Math.min(Math.max(laneIndex, 0), remaining.length - 1)]?.focus();
    return;
  }
  const heading = sourceLane?.querySelector<HTMLElement>('h2');
  if (heading) heading.focus();
  else cards.value?.focus();
}
async function move(task: Task, index: number, keepInLane = false) {
  const column = columns[index];
  if (!column || column === task.column || busy.value) return;
  const fromColumn = task.column;
  const laneTasks = lanes.value.find((l) => l.name === fromColumn)?.tasks ?? [];
  const laneIndex = laneTasks.findIndex((t) => t.key === task.key);
  if (await change(task, { column })) {
    await nextTick();
    restoreBoardFocus(fromColumn, task.key, laneIndex, keepInLane);
  }
}
async function undoTask() {
  await undo();
  await nextTick();
  if (!document.activeElement || document.activeElement === document.body) {
    const firstCard = cards.value?.querySelector<HTMLElement>('button[data-task]');
    if (firstCard) firstCard.focus();
    else cards.value?.focus();
  }
}
function dropColumn(index: number) {
  if (dragged.value) void move(dragged.value, index);
  dragged.value = undefined;
}
function dropDate(date: string, time?: string) {
  if (dragged.value) void change(dragged.value, time === undefined ? { date } : { date, time });
  dragged.value = undefined;
}
function when(task: Task) {
  const date =
    task.date === now
      ? 'Today'
      : task.date === shift(now, 1)
        ? 'Tomorrow'
        : task.date === shift(now, -1)
          ? 'Yesterday'
          : task.date
            ? new Date(task.date).toLocaleDateString(undefined, { timeZone: 'UTC', month: 'short', day: 'numeric' })
            : 'No date';
  return [date, task.time].filter(Boolean).join(' ');
}
const transfer = ref(false);
async function exportCalendar() {
  if (transfer.value || busy.value) return;
  error.value = status.value = '';
  const dated = filtered.value.filter((t) => t.date && t.column !== 'Done');
  if (!dated.length) {
    error.value = 'Add a date to an open task before exporting.';
    return;
  }
  transfer.value = true;
  try {
    const choice = await call('pickSave', { name: 'Tasks.ics' });
    if (!choice) return;
    await call('runTool', {
      kind: 'calendar.write',
      handles: [],
      params: { text: writeCalendar(dated) },
      saveGrant: choice.grant,
    });
    status.value = 'Saved a calendar with ' + dated.length + (dated.length === 1 ? ' task.' : ' tasks.');
  } catch (e) {
    error.value = problem(e);
  } finally {
    transfer.value = false;
  }
}
async function importCalendar() {
  if (transfer.value || busy.value) return;
  error.value = issue.value = status.value = '';
  transfer.value = true;
  try {
    const [file] = await call('pickFiles', { many: false, kinds: ['file'], any: true });
    if (!file) return;
    if (!/\.ics$/i.test(file.name)) throw new Error('Choose a calendar file ending in .ics.');
    const data = await call('runTool', { kind: 'calendar.read', handles: [file.handle], params: {} });
    if (typeof data !== 'string') throw new Error('The calendar could not be read. Choose another file.');
    imported.value = readCalendar(data);
  } catch (e) {
    error.value = e instanceof Error ? e.message : problem(e);
  } finally {
    transfer.value = false;
  }
}
async function importTasks() {
  const list = imported.value?.items;
  if (!list?.length || busy.value) return;
  if (await append('', 'Calendar tasks', list.map((item) => taskLine(item)).join('\n'))) imported.value = undefined;
  else issue.value = error.value;
}
defineExpose({
  redo,
  repeatMove,
  create,
  exportCalendar,
  importCalendar,
  refresh,
  undo: undoTask,
  restore,
  count,
  busy,
  loading,
});
</script>
<template>
  <section class="planning" :aria-label="view" :aria-busy="loading || busy" @dragend="dragged = undefined">
    <div class="feedback row" v-if="error || status || restore || transfer || (!tasks.length && loading)">
      <span v-if="error" role="alert">{{ error }}</span>
      <span v-else role="status">{{
        status || (transfer ? 'Working on calendar…' : restore ? 'Task updated.' : 'Reading tasks…')
      }}</span>
      <button v-if="restore" class="btn" aria-label="Undo task change" type="button" @click="undoTask">Undo</button>
      <button
        v-if="error"
        class="btn"
        type="button"
        @click="
          error = '';
          refresh();
        "
      >
        Refresh
      </button>
      <button v-if="error || status" class="icon-btn" type="button" aria-label="Dismiss" @click="error = status = ''">
        <AppIcon name="close" />
      </button>
    </div>
    <QuickAdd :busy="busy" :add="quickAdd" @details="detail" />
    <div v-if="view === 'Board'" class="workspace">
      <div ref="cards" class="board scroll" tabindex="-1">
        <section
          v-for="(lane, index) in lanes"
          :key="lane.name"
          :aria-label="lane.name"
          :data-lane="lane.name"
          class="lane"
          @dragover.prevent
          @drop.prevent="dropColumn(index)"
        >
          <h2 tabindex="-1">
            <i></i>{{ lane.name }} <span class="muted">{{ lane.tasks.length }}</span>
          </h2>
          <article
            v-for="task in lane.tasks.slice(0, most)"
            :key="task.key"
            class="card"
            :class="{ finished: index === 2, nested: task.depth > 0, dragging: dragged === task }"
            :data-priority="task.priority"
            draggable="true"
            @dragstart="dragged = task"
          >
            <span v-if="task.priority === 'high' || task.priority === 'low'" class="sr">{{
              task.priority === 'high' ? 'High priority' : 'Low priority'
            }}</span>
            <div class="row heading">
              <button
                class="name"
                type="button"
                :data-task="task.key"
                :aria-label="task.title"
                title="Edit task. Use the left and right arrow keys to move it."
                @keydown.left.prevent="move(task, index - 1)"
                @keydown.right.prevent="move(task, index + 1)"
                @click="edit(task)"
              >
                {{ task.title }}
              </button>
              <input
                type="checkbox"
                :aria-label="(index === 2 ? 'Reopen · ' : 'Done · ') + task.title"
                :checked="index === 2"
                @click.prevent="move(task, index === 2 ? 0 : 2, true)"
              />
            </div>
            <progress
              v-if="task.total"
              :value="task.completed"
              :max="task.total"
              :aria-label="task.completed + ' of ' + task.total + ' done'"
            />
            <span class="muted" v-if="task.total">{{ task.completed }} of {{ task.total }} done</span>
            <button
              v-if="location(task.note)"
              type="button"
              class="clip origin accent"
              :title="location(task.note)"
              @click="emit('open', task.note)"
            >
              <AppIcon name="link" :size="14" /> {{ location(task.note) }}
            </button>
            <div class="row detail">
              <span :class="{ accent: task.date && index !== 2 }">{{ when(task) }}</span>
              <button class="clip origin" type="button" :title="'Open ' + task.source" @click="emit('open', task.note)">
                {{ task.source }}
              </button>
            </div>
          </article>
          <button v-if="lane.tasks.length > most" type="button" class="btn wide" @click="most += 200">Show more tasks</button>
          <button class="btn quiet add" type="button" :aria-label="'Add a task to ' + lane.name" @click="create(now, lane.name)">
            <AppIcon name="plus" :size="16" />Add a task
          </button>
        </section>
      </div>
      <TaskCalendar
        v-if="beside"
        compact
        :now="now"
        :tasks="filtered"
        period="Month"
        @create="create"
        @edit="edit"
        @drag="dragged = $event"
        @drop="dropDate"
      />
    </div>
    <TodayList
      v-else-if="view === 'Today'"
      :tasks="filtered"
      :now="now"
      @open="emit('open', $event)"
      @change="change"
      @edit="edit"
    />
    <TaskCalendar
      v-else
      :now="now"
      :tasks="filtered"
      :period="period"
      @create="create"
      @edit="edit"
      @drag="dragged = $event"
      @drop="dropDate"
    />
    <Teleport to="body">
      <ModalDialog v-if="draft" :title="existing ? 'Edit task' : 'New task'" @close="!busy && (draft = undefined)">
        <form class="stack details" @submit.prevent="submit">
          <label>Task<input v-model="draft.title" class="input" type="text" required autofocus maxlength="600" /></label>
          <label v-if="!existing"
            >Note
            <select class="input" aria-label="Note" v-model="destination">
              <option value="">New note</option>
              <option v-for="n in notes" :key="n.id" :value="n.id">{{ n.title || 'Untitled' }}</option>
            </select>
          </label>
          <div class="row wrap">
            <label>Date<input type="date" class="input" v-model="draft.date" /></label>
            <label>Time<input type="time" class="input" v-model="draft.time" /></label>
          </div>
          <div class="row wrap">
            <label
              >Column<select class="input" aria-label="Column" v-model="draft.column">
                <option v-for="name in columns" :key="name">{{ name }}</option>
              </select></label
            >
            <label
              >Priority<select class="input" aria-label="Priority" v-model="draft.priority">
                <option value="high">High</option>
                <option value="normal">Normal</option>
                <option value="low">Low</option>
              </select></label
            >
            <label
              >Repeat<select class="input" aria-label="Repeat" v-model="draft.repeat">
                <option value="once">Once</option>
                <option value="daily">Daily</option>
                <option value="weekdays">Weekdays</option>
                <option value="weekly">Weekly</option>
                <option value="monthly">Monthly</option>
              </select></label
            >
          </div>
          <label v-if="!existing"
            >Subtasks<textarea class="input" v-model="children" rows="2" placeholder="One per line"></textarea>
          </label>
          <p v-if="issue" role="alert">{{ issue }}</p>
          <div class="actions">
            <button v-if="existing" class="btn quiet" type="button" @click="emit('open', existing.note)">Open note</button>
            <button class="btn" type="button" :disabled="busy" @click="draft = undefined">Cancel</button>
            <button class="btn primary" type="submit" :disabled="!draft.title.trim() || busy">Save task</button>
          </div>
        </form>
      </ModalDialog>
      <ModalDialog v-if="imported" title="Import calendar" @close="!busy && (imported = undefined)">
        <form class="stack details" @submit.prevent="importTasks">
          <p>{{ imported.items.length }} tasks will go into a new note called Calendar tasks. The calendar stays unchanged.</p>
          <p v-if="imported.skipped">
            {{ imported.skipped }} entries were skipped because they were finished, incomplete or used unsupported date rules.
          </p>
          <ul class="scroll">
            <li v-for="(item, index) in imported.items" :key="index">{{ item.date }} {{ item.time }} · {{ item.title }}</li>
          </ul>
          <p v-if="issue" role="alert">{{ issue }}</p>
          <div class="actions">
            <button class="btn" type="button" :disabled="busy" @click="imported = undefined">Cancel</button>
            <button class="btn primary" type="submit" :disabled="!imported.items.length || busy">
              Import {{ imported.items.length }} tasks
            </button>
          </div>
        </form>
      </ModalDialog>
    </Teleport>
  </section>
</template>
<style scoped>
.planning,
.workspace,
.board {
  display: flex;
  min-height: 0;
  min-width: 0;
  flex: 1;
}
.planning {
  flex-direction: column;
}
.feedback {
  background: var(--warn-tint);
  color: var(--warn);
  padding: 4px 16px;
  font-size: 13px;
}
.board {
  display: grid;
  grid-template-columns: repeat(3, minmax(182px, 1fr));
  gap: 16px;
  padding: 24px 16px;
  align-items: start;
  background: var(--canvas);
}
.lane {
  min-height: 100%;
  display: flex;
  flex-direction: column;
  gap: 12px;
}
h2 {
  display: flex;
  align-items: center;
  font-size: 14px;
  gap: 8px;
  margin: 0 0 4px 4px;
}
h2 span {
  font-weight: 400;
}
h2 i {
  width: 9px;
  height: 9px;
  border-radius: 50%;
  background: var(--muted);
}
.lane:nth-child(2) i {
  background: var(--warn);
}
.lane:nth-child(3) i {
  background: var(--action);
}
.card {
  position: relative;
  display: grid;
  gap: 8px;
  border-radius: 11px;
  background: var(--panel);
  overflow: hidden;
  padding: 14px;
  border: 1px solid var(--line);
  font-size: 12px;
}
.card[data-priority='high']::before,
.card[data-priority='low']::before {
  content: '';
  position: absolute;
  inset: 0 auto 0 0;
  width: 3px;
  background: var(--danger);
}
.card[data-priority='low']::before {
  background: var(--warn);
}
.card.nested {
  margin-left: 16px;
}
.card.dragging {
  box-shadow: var(--shadow-2);
  opacity: 0.82;
  transform: translateY(-3px);
}
.heading {
  align-items: flex-start;
}
.heading input {
  flex: none;
  width: 17px;
  height: 17px;
  accent-color: var(--action);
}
.name {
  flex: 1;
  min-width: 0;
  font-size: 14px;
  text-align: left;
  font-weight: 500;
  overflow-wrap: anywhere;
  line-height: 1.4;
  padding: 0;
}
.finished .name {
  text-decoration: line-through;
  color: var(--muted);
}
.detail {
  gap: 4px;
  justify-content: space-between;
  font-size: 13px;
  color: var(--muted);
  flex-wrap: wrap;
}
.origin {
  max-width: 100%;
  text-align: right;
  color: var(--muted);
  padding: 0;
}
.origin:hover,
.name:hover {
  color: var(--action);
  text-decoration: underline;
}
.accent {
  color: var(--warn);
}
progress {
  width: 100%;
  accent-color: var(--warn);
  height: 6px;
  border: none;
}
.card:focus-within {
  box-shadow: 0 0 0 2px var(--focus);
}
.detail .accent svg {
  vertical-align: middle;
}
.add {
  align-self: flex-start;
  color: var(--muted);
}
.details {
  width: min(440px, 100%);
  gap: 12px;
}
.details label {
  display: grid;
  gap: 4px;
  font-size: 13px;
  flex: 1;
}
.details .input {
  width: 100%;
  min-width: 0;
}
.details ul {
  max-height: 36vh;
  padding-left: 16px;
}
@media (max-width: 980px) {
  .board {
    gap: 8px;
    padding: 16px 8px;
    grid-template-columns: repeat(3, minmax(155px, 1fr));
  }
  .card {
    padding: 10px;
  }
}
</style>
