<script setup lang="ts">
import type { NoteFile } from '@/bindings/NoteFile';
import ModalDialog from '@/components/ModalDialog.vue';
/** A note changed in another program while words here were not saved yet. Nothing is written until a person chooses. */
defineProps<{ mine: { title: string; text: string }; theirs: NoteFile; busy: boolean }>();
const emit = defineEmits<{ keep: [which: 'mine' | 'theirs' | 'both']; close: [] }>();
</script>
<template>
  <ModalDialog wide title="This note was changed in another program" @close="emit('close')">
    <div class="both">
      <section>
        <h3>Your words here</h3>
        <strong class="clip">{{ mine.title || 'Untitled' }}</strong>
        <pre class="scroll selectable" tabindex="0" aria-label="Your words here">{{ mine.text || 'Empty note' }}</pre>
      </section>
      <section>
        <h3>In the file now</h3>
        <strong class="clip">{{ theirs.title || 'Untitled' }}</strong>
        <pre class="scroll selectable" tabindex="0" aria-label="In the file now">{{ theirs.text || 'Empty note' }}</pre>
      </section>
    </div>
    <p class="muted">The version you do not choose stays in the version history.</p>
    <div class="actions">
      <button type="button" class="btn" :disabled="busy" @click="emit('keep', 'both')">Keep both as two notes</button>
      <button type="button" class="btn" :disabled="busy" @click="emit('keep', 'theirs')">Use the file</button>
      <button type="button" class="btn primary" :disabled="busy" @click="emit('keep', 'mine')">Keep my words</button>
    </div>
  </ModalDialog>
</template>
<style scoped>
.both {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(260px, 100%), 1fr));
  gap: 16px;
}
section {
  display: grid;
  gap: 4px;
  min-width: 0;
}
h3 {
  font-size: 13px;
  color: var(--muted);
}
pre {
  height: min(40vh, 360px);
  padding: 12px;
  border: 1px solid var(--line);
  border-radius: var(--r);
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  font: inherit;
}
.muted {
  margin: 12px 0;
}
.actions {
  flex-wrap: wrap;
}
</style>
