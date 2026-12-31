<script setup lang="ts">
import { computed, ref, shallowRef, nextTick, useTemplateRef } from 'vue';
import type { NoteList } from '../notebook';
import { problem } from '../notebook';
import { call } from '@/lib/bridge';
import AppIcon from '@/components/AppIcon.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import ContextMenu from '@/components/work/ContextMenu.vue';
import type { MenuEntry } from '@/components/work/action';
import TaskCalendar from '../calendar/TaskCalendar.vue';
import TodayList from '../today/TodayList.vue';
import { readCalendar } from '../calendar/ics';
import { saveCalendar } from '../calendar/save';
import {
  blank,
  columns,
  levelTarget,
  readTasks,
  today,
  shift,
  taskLine,
  type Task,
  type Column,
  type Entry,
  type TaskEdit,
} from './tasks';
import { folderOf, inside } from '../organize';
import { decodeLink, label, type Place } from '../links/place';
import { useTasks } from './notebook';
import { waiting } from './waiting';
import { codes, custom, repeatName, taskDates, week } from './repeats';
import QuickAdd from './QuickAdd.vue';
import TaskBatch from './TaskBatch.vue';
import WeeklyReview from './WeeklyReview.vue';
import { remindTask, snoozeFor } from '../reminders/tasks';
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
const {
  tasks,
  notes,
  error,
  status,
  busy,
  loading,
  complete,
  restore,
  grouped,
  undo,
  redo,
  repeatMove,
  refresh,
  change,
  level,
  waitOn,
  together,
  append,
} = useTasks((book) => emit('listed', book));
const now = today();
const byId = computed(() => new Map(notes.value.map((n) => [n.id, n])));
const reviewing = ref(false);
const lineTags = computed(() => {
  const names = new Set<string>();
  for (const task of tasks.value) if (task.tags) for (const tag of task.tags) names.add(tag);
  return names;
});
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
      (!props.tag || t.tags?.includes(props.tag) || byId.value.get(t.note)?.tags.includes(props.tag)) &&
      (!props.folder || inside(folderOf(byId.value.get(t.note)!), props.folder)) &&
      (!props.priority || t.priority === props.priority) &&
      (!q || t.title.toLowerCase().includes(q) || t.source.toLowerCase().includes(q)),
  );
});
const lanes = computed(() => columns.map((name) => ({ name, tasks: filtered.value.filter((t) => t.column === name) })));
const count = computed(() => filtered.value.filter((t) => t.column !== 'Done').length);
const draft = ref<Entry>();
const remind = ref(false);
const preview = computed(() => (draft.value ? taskDates(draft.value) : []));
const frequency = computed({
  get: () => (draft.value?.yearly ? 'yearly' : (draft.value?.repeat ?? 'once')),
  set: (value: Entry['repeat'] | 'yearly') => {
    const item = draft.value!;
    item.repeat = value === 'yearly' ? 'monthly' : value;
    item.yearly = value === 'yearly';
    item.anchor = 0;
    item.on = undefined;
    if (value === 'once') {
      item.interval = item.until = undefined;
      item.fromDone = false;
    }
  },
});
function toggleDay(index: number) {
  const item = draft.value!;
  const selected = item.on?.split(',') ?? [];
  item.on = codes.filter((code, i) => selected.includes(code) !== (index === i)).join(',') || undefined;
}
const existing = shallowRef<Task>();
/** The linked places of the note that the edited task can open by itself. */
const taskPlaces = computed((): Place[] => {
  const own = existing.value;
  if (!own) return [];
  return (byId.value.get(own.note)?.links ?? []).map(decodeLink).filter((p): p is Place => !!p);
});
const waits = computed(() => waiting(tasks.value).labels);
const choice = ref('');
const choiceLimit = ref(100);
const choices = computed(() => {
  const task = existing.value;
  if (!task || task.column === 'Done' || task.repeat !== 'once' || task.after === '') return [];
  return tasks.value
    .filter((t) => t.note === task.note && t.revision === task.revision)
    .map((t, i) => ({ task: t, number: i + 1 }))
    .filter(
      ({ task: t }) =>
        t.key !== task.key && t.repeat === 'once' && t.column !== 'Done' && (!task.after || t.taskId !== task.after),
    );
});
const destination = ref(''),
  children = ref(''),
  issue = ref('');
const imported = shallowRef<ReturnType<typeof readCalendar>>();
let reviewed = new Map<string, string>();
const cards = useTemplateRef<HTMLElement>('cards');
const dragged = shallowRef<Task>();
const menu = useTemplateRef<InstanceType<typeof ContextMenu>>('menu');
const batch = shallowRef<Task[]>();
function taskMenu(event: MouseEvent | KeyboardEvent) {
  if (event instanceof KeyboardEvent && event.key !== 'ContextMenu' && !(event.shiftKey && event.key === 'F10')) return;
  if (busy.value || event.defaultPrevented || !(event.target instanceof Element)) return;
  const row = event.target.closest<HTMLElement>('[data-task-key]');
  if (!row) return;
  const task = filtered.value.find((t) => t.key === row.dataset.taskKey && t.revision === row.dataset.revision);
  if (!task) return;
  event.stopPropagation();
  const done = task.column === 'Done';
  // The arrow keys move a card only on the board.
  const onBoard = !!cards.value?.contains(row),
    at = columns.indexOf(task.column);
  const step = (to: number) => (onBoard && Math.abs(to - at) === 1 ? { keys: to < at ? '←' : '→' } : {});
  const entries: MenuEntry[] = [
    { label: 'Edit task…', icon: 'pen', ...(onBoard ? { keys: 'Enter' } : {}), run: () => edit(task) },
    { label: 'Open note', icon: 'note', run: () => emit('open', task.note) },
    {
      label: done ? 'Reopen' : 'Mark done',
      icon: done ? 'undo' : 'check',
      divide: true,
      ...step(done ? 0 : 2),
      run: () => void move(task, done ? 0 : 2),
    },
  ];
  if (!done) {
    const snooze = snoozeFor(task);
    entries.push(
      {
        label: 'Move to',
        icon: 'column-right',
        items: columns.slice(0, 2).map((name, index) => ({
          label: name,
          checked: task.column === name,
          disabled: task.column === name,
          ...step(index),
          run: () => void move(task, index),
        })),
      },
      {
        label: 'Later by one day',
        icon: 'week',
        run: () => void change(task, { date: shift(task.date > now ? task.date : now, 1) }),
      },
      { label: 'Reschedule…', icon: 'calendar', run: () => edit(task) },
    );
    if (snooze)
      entries.push({
        label: 'Snooze for one hour',
        icon: 'bell',
        run: async () => {
          try {
            await snooze();
            status.value = 'Reminder snoozed for one hour.';
          } catch (e) {
            error.value = e instanceof Error ? e.message : problem(e);
          }
        },
      });
    entries.push({
      label: 'Choose several',
      icon: 'checklist',
      divide: true,
      run: () => {
        issue.value = '';
        batch.value = [task, ...filtered.value.filter((t) => t.key !== task.key && t.column !== 'Done')];
      },
    });
  }
  if (onBoard) {
    for (const move of ['promote', 'demote'] as const) {
      const target = levelTarget(tasks.value, task, move);
      if (!target || !filtered.value.includes(target)) continue;
      entries.push({
        label: move === 'promote' ? 'Promote task' : 'Make subtask of ' + target.title,
        icon: move === 'promote' ? 'indent-less' : 'indent-more',
        run: async () => {
          if (await level(task, move)) {
            await nextTick();
            restoreBoardFocus(task.column, task.key, -1, false);
          }
        },
      });
    }
  }
  void menu.value?.show(event, entries);
}
async function applyBatch(edits: TaskEdit[]) {
  if (await together(edits)) batch.value = undefined;
  else issue.value = error.value;
}
function create(date = now, column: Column = 'To do') {
  existing.value = undefined;
  remind.value = false;
  destination.value = children.value = issue.value = '';
  draft.value = blank(date, column);
}
function edit(task: Task) {
  existing.value = task;
  issue.value = choice.value = '';
  choiceLimit.value = 100;
  const { column, title, date, time, priority, repeat, anchor, interval, yearly, on, until, fromDone, place } = task;
  draft.value = { column, title, date, time, priority, repeat, anchor, interval, yearly, on, until, fromDone, place };
}
async function submit() {
  const item = draft.value;
  if (!item || busy.value) return;
  try {
    const old = existing.value;
    let ok;
    if (old) {
      const fields = Object.entries(item).filter(([k, v]) => old[k as keyof Entry] !== v);
      if (choice.value) {
        if (fields.length) throw new Error('Save the waiting link and other task changes separately.');
        const target = choice.value === 'remove' ? null : choices.value.find(({ task }) => task.key === choice.value)?.task;
        if (target === undefined) throw new Error('This note changed. Reopen the task to choose again.');
        ok = await waitOn(old, target);
      } else if (!fields.length) {
        draft.value = undefined;
        return;
      } else {
        taskLine(item);
        ok = await change(old, Object.fromEntries(fields));
      }
    } else {
      const extra = children.value
        .split(/\r?\n/)
        .map((s) => s.trim())
        .filter(Boolean)
        .map((s) => '  - [ ] ' + s);
      ok = await addTask(
        item,
        remind.value && !!item.time && item.column !== 'Done',
        destination.value,
        item.title.trim(),
        extra,
      );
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
async function addTask(item: Entry, timed: boolean, id: string, title: string, extra: string[] = []) {
  const taskId = timed ? crypto.randomUUID() : undefined;
  const saved = await append(id, title, [taskLine({ ...item, taskId }), ...extra].join('\n'));
  if (!saved) return false;
  if (taskId) {
    const lines = readTasks(saved).filter((t) => t.taskId === taskId);
    if (lines.length === 1) await remindTask(lines[0]!).catch(report);
    else error.value = 'The task was saved without a reminder. Check the task line.';
  }
  return true;
}
/** Puts a line into the note Tasks, which comes to be with the first one. */
function quickAdd(item: Entry, timed: boolean) {
  const target = notes.value.find((n) => n.title.trim().toLowerCase() === 'tasks');
  return addTask(item, timed, target?.id ?? '', 'Tasks');
}
function detail(item: Entry, timed: boolean) {
  create();
  remind.value = timed;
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
const updateNote = ref('');
const updates = computed(() => imported.value?.updates.filter((edit) => edit.task.note === updateNote.value) ?? []);
const updateNotes = computed(() => new Map(imported.value?.updates.map(({ task }) => [task.note, task.source])));
async function exportCalendar() {
  if (transfer.value || busy.value) return;
  error.value = status.value = '';
  const chosen = filtered.value;
  transfer.value = true;
  try {
    status.value =
      (await saveCalendar(
        chosen,
        'Tasks.ics',
        async () => !!(await refresh()) && chosen.every((t) => byId.value.get(t.note)?.revision === t.revision),
      )) ?? '';
  } catch (e) {
    error.value = e instanceof Error ? e.message : problem(e);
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
    if (!(await refresh())) throw new Error('Not all tasks could be checked. Refresh the task list before importing.');
    reviewed = new Map(notes.value.map((n) => [n.id, n.revision]));
    imported.value = readCalendar(data, tasks.value);
    updateNote.value = imported.value.updates[0]?.task.note ?? '';
  } catch (e) {
    error.value = e instanceof Error ? e.message : problem(e);
  } finally {
    transfer.value = false;
  }
}
async function importTasks(replace = false) {
  const list = imported.value?.items;
  const edits = updates.value;
  if (!list || !(replace ? edits.length : list.length) || busy.value || loading.value) return;
  const complete = await refresh();
  if (list !== imported.value?.items || edits !== updates.value) return;
  if (!complete || reviewed.size !== notes.value.length || notes.value.some((n) => reviewed.get(n.id) !== n.revision)) {
    issue.value = 'The task list changed or could not be checked. Cancel and preview the calendar again.';
    return;
  }
  const saved = replace
    ? await together(edits)
    : await append('', 'Calendar tasks', list.map((item) => taskLine(item)).join('\n'));
  if (saved) imported.value = undefined;
  else issue.value = error.value;
}
defineExpose({
  redo,
  repeatMove,
  create,
  lineTags,
  review() {
    reviewing.value = true;
  },
  exportCalendar,
  importCalendar,
  refresh,
  undo: undoTask,
  restore,
  grouped,
  count,
  busy,
  loading,
});
</script>
<template>
  <section
    class="planning"
    :aria-label="view"
    :aria-busy="loading || busy"
    @dragend="dragged = undefined"
    @contextmenu="taskMenu"
    @keydown="taskMenu"
  >
    <ContextMenu ref="menu" label="Task actions" />
    <div class="feedback row" v-if="error || status || restore || grouped || transfer || (!tasks.length && loading)">
      <span v-if="error" role="alert">{{ error }}</span>
      <span v-else role="status">{{
        status || (transfer ? 'Working on calendar…' : restore || grouped ? 'Tasks updated.' : 'Reading tasks…')
      }}</span>
      <button v-if="restore || grouped" class="btn" aria-label="Undo task change" type="button" @click="undoTask">Undo</button>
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
            :data-task-key="task.key"
            :data-revision="task.revision"
            class="card"
            :class="{ finished: index === 2, nested: task.depth > 0, dragging: dragged === task }"
            :style="{ '--level': Math.min(task.depth, 3) }"
            :data-priority="task.priority"
            draggable="true"
            @dragstart="dragged = task"
          >
            <span v-if="task.depth" class="sr">Subtask, level {{ task.depth + 1 }}</span>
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
            <span v-if="task.after !== undefined" class="waiting">{{ waits.get(task.key) }}</span>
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
      <WeeklyReview
        v-if="reviewing"
        :notes="byId"
        :tasks="filtered"
        :filtered="!!(tag || folder || priority || search.trim())"
        :complete="complete"
        @close="reviewing = false"
        @open="emit('open', $event)"
        @edit="edit"
      />
      <TaskBatch
        v-if="batch"
        :tasks="batch"
        :now="now"
        :busy="busy"
        :issue="issue"
        @close="batch = undefined"
        @apply="applyBatch"
      />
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
            <label>Date<input type="date" class="input" v-model="draft.date" @input="draft.anchor = 0" /></label>
            <label>Time<input type="time" class="input" v-model="draft.time" /></label>
            <label v-if="!existing && draft.time && draft.column !== 'Done'" class="check"
              ><input type="checkbox" v-model="remind" />Remind me</label
            >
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
              >Repeat<select class="input" aria-label="Repeat" v-model="frequency">
                <option value="once">Once</option>
                <option value="daily">Daily</option>
                <option value="weekdays">Weekdays</option>
                <option value="weekly">Weekly</option>
                <option value="monthly">Monthly</option>
                <option value="yearly">Yearly</option>
              </select></label
            >
          </div>
          <template v-if="draft.repeat !== 'once'">
            <div class="row wrap">
              <label
                >Interval<input
                  type="number"
                  class="input"
                  :value="draft.interval ?? 1"
                  aria-label="Repeat interval"
                  min="1"
                  max="999"
                  required
                  @input="draft.interval = ($event.target as HTMLInputElement).valueAsNumber"
              /></label>
              <label
                >Repeat until<input type="date" class="input" v-model="draft.until" aria-label="Repeat until" :min="draft.date"
              /></label>
            </div>
            <div v-if="draft.repeat === 'weekly'" role="group" aria-label="Weekdays after the first date" class="row wrap days">
              <label v-for="(day, i) in week" :key="day"
                ><input type="checkbox" :aria-label="day" :checked="draft.on?.includes(codes[i]!)" @change="toggleDay(i)" />{{
                  day.slice(0, 3)
                }}</label
              >
            </div>
            <label class="check"><input type="checkbox" v-model="draft.fromDone" />Repeat from completion</label>
            <div class="muted" role="status">
              <p v-if="draft.fromDone">
                Dates assume on-time completion. Finishing late moves the next date. Finishing early does not.
              </p>
              <p v-if="preview.length">{{ repeatName(draft) }} · {{ preview.join(' · ') }}</p>
              <p v-if="custom(draft) && draft.time && (existing || remind)">Done sets the next alert.</p>
            </div>
          </template>
          <label v-if="existing && (existing.after !== undefined || choices.length)">
            Waiting on
            <select class="input" aria-label="Waiting on" v-model="choice">
              <option value="">{{ waits.get(existing.key) || 'No task' }}</option>
              <option v-if="existing.after !== undefined" value="remove">
                {{ existing.after ? 'Remove link' : 'Remove all waiting markers' }}
              </option>
              <option v-for="row in choices.slice(0, choiceLimit)" :key="row.task.key" :value="row.task.key">
                {{ row.number }}. {{ row.task.title }}
              </option>
            </select>
            <span class="waiting" v-if="existing.after === ''">{{ existing.line }}</span>
            <span class="muted" v-else-if="choice && choice !== 'remove'"
              >Uses visible IDs on both lines in this note. You can still mark either task done.</span
            >
            <span class="muted" v-else-if="choices.length">Open tasks that do not repeat, in note order.</span>
          </label>
          <label v-if="existing && taskPlaces.length">
            Open a place
            <select class="input" aria-label="Linked place" v-model="draft.place">
              <option :value="undefined">This note only</option>
              <option v-for="p in taskPlaces" :key="p.key" :value="p.key">{{ label(p) }}</option>
            </select>
            <span class="muted">The task and its reminder open this place.</span>
          </label>
          <button type="button" class="btn" v-if="existing && choices.length > choiceLimit" @click="choiceLimit += 200">
            Show more tasks to wait on
          </button>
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
        <form class="stack details" @submit.prevent="importTasks()">
          <p v-if="imported.items.length">
            Import adds {{ imported.items.length }} tasks to a new note called Calendar tasks. Limited repeats become separate
            dates in local time.
          </p>
          <p v-else>No new tasks to import.</p>
          <p v-if="imported.existing">Already in the notebook: {{ imported.existing }}.</p>
          <p v-if="imported.conflicts.length">
            Changed or copied tasks: {{ imported.conflicts.length }}.
            {{ imported.conflicts.slice(0, 3).join(', ') }}
            Import leaves these alone. Missing dates are never removed.
          </p>
          <template v-if="updates.length">
            <label
              >Update existing tasks in one note
              <select v-model="updateNote" class="input" :disabled="busy || loading">
                <option v-for="[id, name] of updateNotes" :key="id" :value="id">{{ name }}</option>
              </select>
            </label>
            <p>
              Check which version is newer. Update existing replaces only the {{ updates.length }} lines shown below. It does not
              add new tasks.
            </p>
          </template>
          <p v-if="imported.skipped">
            {{ imported.skipped }} entries were skipped because they were finished, incomplete or used unsupported date rules.
          </p>
          <ul class="scroll">
            <li v-for="edit in updates" :key="edit.task.key">
              In note: {{ edit.task.line }}<br />From calendar: {{ edit.replacement }}
            </li>
            <li v-for="(item, index) in imported.items" :key="index">
              {{ item.date }} {{ item.time }} · {{ item.title }}<span v-if="item.repeat !== 'once'"> · {{ item.repeat }}</span>
            </li>
          </ul>
          <p v-if="issue" role="alert">{{ issue }}</p>
          <div class="actions">
            <button class="btn" type="button" :disabled="busy" @click="imported = undefined">Cancel</button>
            <button v-if="updates.length" class="btn" type="button" :disabled="busy || loading" @click="importTasks(true)">
              Update existing
            </button>
            <button v-if="imported.items.length" class="btn primary" type="submit" :disabled="busy || loading">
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
  padding: 16px;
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
  margin-left: calc(var(--level) * 12px);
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
.waiting {
  color: var(--warn);
  overflow-wrap: anywhere;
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
  min-width: 0;
}
.details .check {
  display: flex;
  align-items: center;
  flex: none;
}
.days label {
  justify-items: center;
  min-width: 32px;
}
.details .input {
  width: 100%;
  min-width: 0;
}
.details ul {
  max-height: 36vh;
  padding-left: 16px;
  overflow-wrap: anywhere;
}
@media (max-width: 980px) {
  .board {
    gap: 8px;
    padding: 16px 8px;
    grid-template-columns: repeat(3, minmax(155px, 1fr));
  }
  .card {
    padding: 12px;
  }
}
</style>
