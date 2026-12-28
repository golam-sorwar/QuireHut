<script setup lang="ts">
import { computed } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import { groups, shift, type Task, type Entry } from '../board/tasks';
const props = defineProps<{ tasks: Task[]; now: string }>();
const emit = defineEmits<{ change: [Task, Partial<Entry>]; open: [string]; edit: [Task] }>();
const days = computed(() => groups(props.tasks, props.now));
</script>
<template>
  <div class="agenda scroll" aria-label="Today">
    <section v-for="group of days" :key="group.name">
      <h2>
        {{ group.name }} <span class="muted">{{ group.tasks.length }}</span>
      </h2>
      <TransitionGroup name="leave">
        <div v-for="task in group.tasks" :key="task.key" class="row task" :data-priority="task.priority">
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
