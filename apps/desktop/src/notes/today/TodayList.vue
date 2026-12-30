<script setup lang="ts">
import { computed, nextTick, ref, shallowRef, useTemplateRef, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import DueList from '../reminders/DueList.vue';
import { groups, shift, type Task, type Entry } from '../board/tasks';
const props = defineProps<{ tasks: Task[]; now: string }>();
const emit = defineEmits<{ change: [Task, Partial<Entry>]; open: [string]; edit: [Task] }>();
const days = computed(() => groups(props.tasks, props.now));
const dateLabel = new Intl.DateTimeFormat(undefined, { dateStyle: 'full', timeZone: 'UTC' });
/** Very long groups come in parts, so that thousands of tasks open as fast as ten. */
const most = ref(100);
const dragged = shallowRef<Task>(),
  over = ref('');
const dateOf = (name: string) => (name === 'Today' ? props.now : name === 'Tomorrow' ? shift(props.now, 1) : '');
function hover(e: DragEvent, name: string) {
  if (!dragged.value || !dateOf(name)) return;
  e.preventDefault();
  over.value = name;
}
function drop(name: string) {
  const task = dragged.value,
    date = dateOf(name);
  dragged.value = undefined;
  over.value = '';
  if (task && date && task.date !== date) emit('change', task, { date });
}
const agenda = useTemplateRef<HTMLElement>('agenda');
let pendingFocus: { group: string; index: number; action: 'done' | 'later' } | null = null;
function act(group: string, index: number, task: Task, patch: Partial<Entry>, action: 'done' | 'later') {
  pendingFocus = { group, index, action };
  emit('change', task, patch);
}
watch(
  days,
  async () => {
    const target = pendingFocus;
    if (!target) return;
    pendingFocus = null;
    await nextTick();
    const section = agenda.value?.querySelector<HTMLElement>(`section[data-group="${target.group}"]`);
    const rows = section?.querySelectorAll<HTMLElement>('[data-task-row]');
    if (rows && rows.length > 0) {
      const row = rows[Math.min(target.index, rows.length - 1)]!;
      const btn =
        row.querySelector<HTMLButtonElement>(`button[data-action="${target.action}"]`) ??
        row.querySelector<HTMLButtonElement>('button');
      btn?.focus();
    } else {
      const heading = section?.querySelector<HTMLElement>('h2');
      if (heading) heading.focus();
      else agenda.value?.focus();
    }
  },
  { flush: 'post' },
);
</script>
<template>
  <div ref="agenda" class="agenda scroll" aria-label="Today" tabindex="-1">
    <DueList class="alerts" />
    <section
      v-for="group of days"
      :key="group.name"
      :aria-label="group.name"
      :data-group="group.name"
      :class="{ over: over === group.name }"
      @dragover="hover($event, group.name)"
      @dragleave.self="over = ''"
      @drop.prevent="drop(group.name)"
    >
      <h2 tabindex="-1">
        {{ group.name }} <span class="muted">{{ group.tasks.length }}</span>
      </h2>
      <TransitionGroup name="leave">
        <div v-for="(task, index) in group.tasks.slice(0, most)" :key="task.key">
          <h3 v-if="group.name === 'Upcoming' && task.date !== group.tasks[index - 1]?.date">
            <time :datetime="task.date">{{ dateLabel.format(new Date(task.date)) }}</time>
          </h3>
          <div
            class="row task"
            :data-priority="task.priority"
            :data-task-key="task.key"
            :data-revision="task.revision"
            data-task-row
            draggable="true"
            title="Drag to Today or Tomorrow"
            @dragstart="dragged = task"
            @dragend="
              dragged = undefined;
              over = '';
            "
          >
            <span v-if="task.priority === 'high' || task.priority === 'low'" class="sr">{{
              task.priority === 'high' ? 'High priority' : 'Low priority'
            }}</span>
            <button
              type="button"
              class="btn quiet"
              data-action="done"
              :aria-label="'Done · ' + task.title"
              @click="act(group.name, index, task, { column: 'Done' }, 'done')"
            >
              <AppIcon name="check" :size="16" />Done
            </button>
            <div class="grow">
              <button class="clip name" type="button" @click="emit('edit', task)">{{ task.title }}</button>
              <button
                class="clip muted origin"
                type="button"
                :aria-label="'Open ' + task.source + ' for ' + task.title"
                @click="emit('open', task.note)"
              >
                {{ task.source }}
              </button>
            </div>
            <span class="muted">{{ group.name === 'Upcoming' ? '' : task.date }} {{ task.time }}</span>
            <button
              type="button"
              class="btn"
              data-action="later"
              :aria-label="'Later · ' + task.title"
              :title="'Move ' + task.title + ' one day later'"
              @click="act(group.name, index, task, { date: shift(task.date < now ? now : task.date, 1) }, 'later')"
            >
              Later
            </button>
          </div>
        </div>
      </TransitionGroup>
      <button v-if="group.tasks.length > most" type="button" class="btn wide" @click="most += 200">Show more tasks</button>
      <p v-if="!group.tasks.length" class="muted">{{ group.name === 'Overdue' ? 'Nothing overdue.' : 'No tasks scheduled.' }}</p>
    </section>
  </div>
</template>
<style scoped>
.agenda {
  background: var(--panel);
  height: 100%;
  padding: 24px;
  flex: 1;
}
section {
  width: min(820px, 100%);
  margin: 0 auto 24px;
}
.alerts {
  width: min(820px, 100%);
  margin: 0 auto 24px;
}
.over {
  outline: 2px dashed var(--warn);
  outline-offset: 8px;
  border-radius: var(--r);
}
h2 {
  display: flex;
  align-items: center;
  font-size: 16px;
  gap: 8px;
  margin: 0 0 12px;
}
h3 {
  margin: 16px 0 8px;
  font-size: 14px;
}
h2 span,
p {
  font-size: 13px;
  font-weight: 400;
}
.task {
  font-size: 13px;
  gap: 12px;
  padding: 12px 8px;
  border-top: 1px solid var(--line);
  border-left: 3px solid transparent;
}
.task[data-priority='high'] {
  border-left-color: var(--danger);
}
.task > .grow {
  display: grid;
  min-width: 0;
}
.name,
.origin {
  text-align: left;
  color: inherit;
  padding: 0;
  display: block;
  /* Two places to press lie over each other, so each is large enough on its own. */
  min-height: 24px;
}
.name {
  font-size: 14px;
  font-weight: 500;
}
.origin {
  font-size: 12px;
  color: var(--muted);
}
.origin:hover,
.name:hover {
  text-decoration: underline;
}
@media (prefers-reduced-motion: no-preference) {
  .leave-leave-active {
    transition:
      opacity 180ms ease,
      transform 180ms ease;
  }
  .leave-leave-to {
    opacity: 0;
    transform: translateY(-4px);
  }
}
</style>
