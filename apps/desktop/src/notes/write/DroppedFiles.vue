<script setup lang="ts">
import { ref } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import type { Way } from './dropped';
/** Asks once what should become of files that hold words, such as a letter or a table. */
defineProps<{ names: string[] }>();
const emit = defineEmits<{ pick: [way: Way, always: boolean]; close: [] }>();
const always = ref(false);
</script>
<template>
  <ModalDialog :title="names.length === 1 ? 'Add ' + names[0] : 'Add ' + names.length + ' files'" @close="emit('close')">
    <div class="stack ways">
      <button type="button" class="btn way" @click="emit('pick', 'content', always)">
        <AppIcon name="note" :size="20" />
        <span
          ><strong>Put the content in the note</strong><span class="muted">Words, tables and pictures you can change</span></span
        >
      </button>
      <button type="button" class="btn way" @click="emit('pick', 'attach', always)">
        <AppIcon name="link" :size="20" />
        <span
          ><strong>{{ names.length === 1 ? 'Keep it as an attached file' : 'Keep them as attached files' }}</strong
          ><span class="muted"
            >A link to the original, not a copy. Moving the file can break the link. Notebook backups leave the file out.</span
          ></span
        >
      </button>
      <button type="button" class="btn way" @click="emit('pick', 'copy', always)">
        <AppIcon name="copy" :size="20" />
        <span
          ><strong>{{ names.length === 1 ? 'Copy it into the notebook' : 'Copy them into the notebook' }}</strong
          ><span class="muted">The copy moves with the notes and goes into backups. The original stays as it is.</span></span
        >
      </button>
      <button v-if="names.length > 1" type="button" class="btn way" @click="emit('pick', 'notes', false)">
        <AppIcon name="note" :size="20" />
        <span><strong>One note for each file</strong><span class="muted">This note stays as it is</span></span>
      </button>
      <label class="row"><input v-model="always" type="checkbox" /> Always do this. You can change it in Settings.</label>
    </div>
  </ModalDialog>
</template>
<style scoped>
.ways {
  gap: 8px;
}
.way {
  justify-content: flex-start;
  height: auto;
  padding: 12px 16px;
  gap: 12px;
  text-align: left;
  white-space: normal;
}
.way > span {
  display: grid;
  gap: 2px;
}
.way strong {
  font-weight: 600;
}
</style>
