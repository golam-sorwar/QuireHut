<script lang="ts">
/**
 * What is in a copy that was just saved, as it was read back from the disk. For workbooks and documents.
 *
 * Props
 *   name     The name of the saved file.
 *   report   What the check found, in short sentences for people. Leave it out while the copy is still being read.
 *              kept     What is in the copy as it was, such as "3 sheets" or "2 pictures".
 *              changed  What is different on purpose, such as "B4: 12 → 15".
 *              left     What the original has and the copy does not. An empty list says that nothing was found missing.
 *              note     One sentence on how far the check went, when it did not read everything.
 *   problem  Why the copy could not be checked. The copy itself is still there.
 *   canOpen  Whether the copy can be opened from here. True unless it is set to false.
 *
 * Events
 *   open     The person wants to open the copy.
 *   close    The person is done.
 *
 * Slot
 *   default  More to show below the lists, such as a link to a longer comparison.
 */
export interface CopyReport {
  kept: string[];
  changed: string[];
  left: string[];
  note?: string;
}
/** More lines than this are counted and not shown. */
const SHOWN = 100;
</script>
<script setup lang="ts">
import { computed } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import ModalDialog from '@/components/ModalDialog.vue';
const props = withDefaults(defineProps<{ name: string; report?: CopyReport; problem?: string; canOpen?: boolean }>(), {
  canOpen: true,
});
const emit = defineEmits<{ open: []; close: [] }>();
const parts = computed(() => {
  const r = props.report;
  if (!r) return [];
  return [
    { title: 'Left out', icon: r.left.length ? 'warning' : 'check', lines: r.left, none: 'Nothing was found missing.' },
    { title: 'Changed', icon: 'pen', lines: r.changed, none: 'No difference was found.' },
    { title: 'Kept', icon: 'check', lines: r.kept, none: 'Nothing to list.' },
  ] as const;
});
</script>
<template>
  <ModalDialog title="Check the saved copy" @close="emit('close')">
    <div class="stack saved-copy scroll">
      <p>
        <strong>{{ name }}</strong>
      </p>
      <p v-if="problem" role="alert">The copy was saved, but it could not be checked. {{ problem }}</p>
      <p v-else-if="!report" role="status">Reading the saved copy…</p>
      <template v-else>
        <section v-for="part in parts" :key="part.title" class="stack">
          <h3 class="row"><AppIcon :name="part.icon" :size="16" />{{ part.title }}</h3>
          <ul v-if="part.lines.length">
            <li v-for="(line, i) in part.lines.slice(0, SHOWN)" :key="i">{{ line }}</li>
          </ul>
          <p v-else class="hint">{{ part.none }}</p>
          <p v-if="part.lines.length > SHOWN" class="hint">
            {{ (part.lines.length - SHOWN).toLocaleString() }} more are not shown here.
          </p>
        </section>
        <p v-if="report.note" class="hint">{{ report.note }}</p>
      </template>
      <slot />
    </div>
    <div class="row">
      <button type="button" class="btn" @click="emit('close')">Close</button>
      <button v-if="canOpen" type="button" class="btn primary" @click="emit('open')">Open the copy</button>
    </div>
  </ModalDialog>
</template>
<style scoped>
.saved-copy {
  max-height: min(60vh, 480px);
  overflow-wrap: anywhere;
}
section {
  gap: 4px;
  padding-top: 12px;
  border-top: 1px solid var(--line);
}
h3 {
  gap: 8px;
}
ul {
  margin: 0;
  padding-left: 24px;
}
</style>
