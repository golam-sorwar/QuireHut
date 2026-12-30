<script setup lang="ts">
import { computed, ref } from 'vue';
import ModalDialog from '@/components/ModalDialog.vue';
import { previewChange, shift, valid, type Task, type TaskEdit } from './tasks';

const props = defineProps<{ tasks: Task[]; now: string; busy: boolean; issue: string }>();
const emit = defineEmits<{ close: []; apply: [edits: TaskEdit[]] }>();
const action = ref<'Done' | 'Doing' | 'To do' | 'Later' | 'Reschedule'>('Done');
const date = ref(props.now);
const most = ref(100);
const selected = ref(new Set([props.tasks[0]!.key]));
/** Reviewed tasks can come from several notes. Each line still shows its own change before anything is written. */
const several = computed(() => new Set(props.tasks.map((task) => task.note)).size > 1);
const preview = computed(() => {
  const edits = new Map<string, TaskEdit>();
  if (action.value === 'Reschedule' && !valid(date.value)) return { edits, error: 'Choose a date.' };
  try {
    for (const task of props.tasks.slice(0, most.value)) {
      if (!selected.value.has(task.key)) continue;
      const changes =
        action.value === 'Later'
          ? { date: shift(task.date > props.now ? task.date : props.now, 1) }
          : action.value === 'Reschedule'
            ? { date: date.value }
            : { column: action.value };
      const edit = previewChange(task, changes);
      if (edit.replacement !== task.line) edits.set(task.key, edit);
    }
  } catch {
    return { edits, error: 'Check the selected task lines and dates.' };
  }
  return { edits, error: '' };
});
</script>
<template>
  <ModalDialog title="Change several tasks" @close="!busy && emit('close')">
    <div class="stack batch">
      <p>
        {{
          several
            ? 'Open tasks in several notes. Check the changes below. One Undo restores every note.'
            : 'Open tasks in ' + tasks[0]!.source + '. Check the changes below. One Undo restores the whole note.'
        }}
      </p>
      <label
        >Action
        <select v-model="action" class="input" :disabled="busy">
          <option value="Done">Mark done</option>
          <option value="Doing">Move to Doing</option>
          <option value="To do">Move to To do</option>
          <option value="Later">Later by one day</option>
          <option value="Reschedule">Reschedule</option>
        </select>
      </label>
      <label v-if="action === 'Reschedule'">New date <input type="date" class="input" v-model="date" :disabled="busy" /></label>
      <div class="scroll">
        <label v-for="task in tasks.slice(0, most)" :key="task.key" class="choice">
          <input type="checkbox" v-model="selected" :value="task.key" :disabled="busy" />
          <span
            >{{ several ? task.source + ' · ' : '' }}{{ task.line
            }}<strong v-if="preview.edits.has(task.key)">→ {{ preview.edits.get(task.key)!.replacement }}</strong></span
          >
        </label>
        <button v-if="tasks.length > most" type="button" class="btn" @click="most += 100">Show more tasks</button>
      </div>
      <p v-if="issue || preview.error" role="alert">{{ issue || preview.error }}</p>
      <div class="actions">
        <button class="btn" type="button" :disabled="busy" @click="emit('close')">Cancel</button>
        <button
          class="btn primary"
          type="button"
          :disabled="busy || !!preview.error || !preview.edits.size"
          @click="emit('apply', [...preview.edits.values()])"
        >
          Apply {{ preview.edits.size }} {{ preview.edits.size === 1 ? 'change' : 'changes' }}
        </button>
      </div>
    </div>
  </ModalDialog>
</template>
<style scoped>
.batch {
  width: min(480px, 100%);
  gap: 12px;
  overflow-wrap: anywhere;
}
.scroll {
  max-height: 38vh;
}
.choice {
  display: flex;
  align-items: start;
  gap: 8px;
  padding: 8px 0;
}
strong {
  display: block;
  white-space: pre-wrap;
}
</style>
