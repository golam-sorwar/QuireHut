<script setup lang="ts">
import { computed, ref, shallowRef } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import DueList from '../reminders/DueList.vue';
import { groups, shift, type Task, type Entry } from '../board/tasks';
const props = defineProps<{ tasks: Task[]; now: string }>();
const emit = defineEmits<{ change: [Task, Partial<Entry>]; open: [string]; edit: [Task] }>();
const days = computed(() => groups(props.tasks, props.now));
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
</script>
<template>
  <div class="agenda scroll" aria-label="Today">
    <DueList class="alerts" />
    <section
      v-for="group of days"
      :key="group.name"
      :aria-label="group.name"
      :class="{ over: over === group.name }"
      @dragover="hover($event, group.name)"
      @dragleave.self="over = ''"
      @drop.prevent="drop(group.name)"
    >
      <h2>
        {{ group.name }} <span class="muted">{{ group.tasks.length }}</span>
      </h2>
      <TransitionGroup name="leave">
        <div
          v-for="task in group.tasks.slice(0, most)"
          :key="task.key"
          class="row task"
          :data-priority="task.priority"
          draggable="true"
          title="Drag to Today or Tomorrow"
          @dragstart="dragged = task"
          @dragend="
            dragged = undefined;
            over = '';
          "
        >
          <button
            type="button"
            class="btn quiet"
            :aria-label="'Done · ' + task.title"
            @click="emit('change', task, { column: 'Done' })"
          >
            <AppIcon name="check" :size="16" />Done
          </button>
          <div class="grow">
            <button class="clip name" type="button" @click="emit('edit', task)">{{ task.title }}</button>
            <button class="clip muted origin" type="button" @click="emit('open', task.note)">{{ task.source }}</button>
          </div>
          <span class="muted">{{ task.date }} {{ task.time }}</span>
          <button
            type="button"
            class="btn"
            :title="'Move ' + task.title + ' one day later'"
            @click="emit('change', task, { date: shift(task.date < now ? now : task.date, 1) })"
          >
            Later
          </button>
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
  padding: 20px;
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
  font-size: 17px;
  gap: 8px;
  margin: 0 0 12px;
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
  gap: 4px;
}
.name,
.origin {
  text-align: left;
  color: inherit;
  padding: 0;
  display: block;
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
