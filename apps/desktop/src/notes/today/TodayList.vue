<script setup lang="ts">
import { computed, nextTick, useTemplateRef, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import { groups, shift, type Task, type Entry } from '../board/tasks';
const props = defineProps<{ tasks: Task[]; now: string }>();
const emit = defineEmits<{ change: [Task, Partial<Entry>]; open: [string]; edit: [Task] }>();
const days = computed(() => groups(props.tasks, props.now));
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
    <section v-for="group of days" :key="group.name" :data-group="group.name">
      <h2 tabindex="-1">
        {{ group.name }} <span class="muted">{{ group.tasks.length }}</span>
      </h2>
      <TransitionGroup name="leave">
        <div
          v-for="(task, index) in group.tasks"
          :key="task.key"
          class="row task"
          :data-priority="task.priority"
          data-task-row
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
          <span class="muted">{{ task.date }} {{ task.time }}</span>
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
      </TransitionGroup>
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
