<script setup lang="ts">
import { computed, ref } from 'vue';
import { call } from '@/lib/bridge';
import { nextSteps, type NextStep } from '@/lib/nextSteps';
import { rememberOrigin } from '@/lib/sendTo/route';
import { active, identify, openFiles, openTool, report, tabs } from '@/lib/store';

const props = defineProps<{ source: string; outputs: { handle: string; name: string }[]; disabled?: boolean }>();
const selected = ref('');
const options = computed(() => props.outputs.filter((o) => nextSteps(props.source, o.name).length));
const output = computed(() => options.value.find((o) => o.handle === selected.value) ?? options.value[0]);
const busy = ref(false);

async function choose(step: NextStep) {
  if (!output.value || busy.value || props.disabled) return;
  const from = active.value;
  const focus = document.activeElement instanceof HTMLElement ? document.activeElement : undefined;
  busy.value = true;
  let handle = '';
  try {
    const file = await call('useOutput', { handle: output.value.handle, keep: true });
    handle = file.handle;
    const ready = step.tool && step.tool !== 'data-studio' ? await identify(file) : file;
    if (ready.error) throw ready.error;
    if (active.value !== from) return;
    if (step.tool) openTool(step.tool, [ready], step.compare ? { compare: true } : {});
    else await openFiles([ready], step.label === 'Open and read' ? 'view' : '');
    const target = tabs.find((t) =>
      t.kind === 'document' ? t.file.handle === handle : t.kind === 'tool' && t.files.some((f) => f.handle === handle),
    );
    if (target) {
      rememberOrigin({ id: from.id, focus }, target.id);
      handle = '';
    }
  } catch (e) {
    report(e);
  } finally {
    if (handle) void call('forget', { handles: [handle] }).catch(report);
    busy.value = false;
  }
}
</script>
<template>
  <details v-if="output" class="steps">
    <summary>Next steps</summary>
    <select
      v-if="options.length > 1"
      aria-label="Result for next step"
      class="select"
      :value="output.handle"
      :disabled="busy"
      @change="selected = ($event.target as HTMLSelectElement).value"
    >
      <option v-for="o in options" :key="o.handle" :value="o.handle">{{ o.name }}</option>
    </select>
    <div class="choices">
      <button
        v-for="step in nextSteps(source, output.name)"
        :key="step.label"
        type="button"
        class="btn"
        :disabled="disabled || busy"
        @click="choose(step)"
      >
        {{ step.label }}
      </button>
    </div>
  </details>
</template>
<style scoped>
.steps {
  min-width: 0;
}
summary {
  cursor: pointer;
  font-weight: 600;
  padding: 4px 0;
}
.choices {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
  margin-top: 6px;
}
</style>
