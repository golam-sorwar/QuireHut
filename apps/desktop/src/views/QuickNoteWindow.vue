<script setup lang="ts">
/** The small window for a note over other programs. It keeps its words when it closes, however that happens. */
import { onBeforeUnmount, onMounted, ref, useTemplateRef } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import { onQuickClose, quickNote } from '@/lib/bridge';
import { label } from '@/lib/shortcuts';
import { firstLine } from '@/notes/organize';

const text = ref(''),
  busy = ref(false),
  failure = ref('');
const input = useTemplateRef<HTMLTextAreaElement>('input');
let stop: (() => void) | undefined;
async function done(show = false) {
  if (busy.value) return;
  busy.value = true;
  failure.value = '';
  try {
    await quickNote(firstLine(text.value), text.value, show);
    text.value = '';
  } catch {
    failure.value = 'Couldn’t keep this note. Copy it, open QuireHut and check the notes folder.';
  } finally {
    busy.value = false;
    input.value?.focus();
  }
}
/** Only this button lets words go. */
function discard() {
  text.value = '';
  void done();
}
onMounted(async () => {
  input.value?.focus();
  stop = await onQuickClose(() => void done());
});
onBeforeUnmount(() => stop?.());
</script>
<template>
  <main class="quick" @keydown.esc.prevent="done()" @keydown.ctrl.enter.prevent="done()" @keydown.meta.enter.prevent="done()">
    <textarea ref="input" v-model="text" class="input" aria-label="Quick note" placeholder="Write a note" maxlength="50000" />
    <p v-if="failure" role="alert">{{ failure }}</p>
    <div class="row">
      <button
        type="button"
        class="btn quiet"
        title="Open QuireHut"
        aria-label="Open QuireHut"
        :disabled="busy"
        @click="done(true)"
      >
        <AppIcon name="open" :size="18" />
      </button>
      <span class="grow" />
      <button v-if="text" type="button" class="btn quiet" :disabled="busy" @click="discard">Discard</button>
      <button type="button" class="btn primary" :disabled="busy" :title="label('Mod+Enter')" @click="done()">
        {{ text.trim() ? 'Save' : 'Close' }}
      </button>
    </div>
  </main>
</template>
<style scoped>
.quick {
  height: 100vh;
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 12px;
  background: var(--panel);
  color: var(--ink);
}
textarea {
  flex: 1;
  min-height: 0;
  height: auto;
  padding: 8px 12px;
  resize: none;
  font-size: 14px;
  line-height: 1.5;
}
.grow {
  flex: 1;
}
</style>
