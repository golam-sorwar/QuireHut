<script setup lang="ts">
import { computed, ref } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import AppIcon from '@/components/AppIcon.vue';
import FileList from '@/components/FileList.vue';
import { createFrom } from '@/lib/pdfTask';
import { openTool } from '@/lib/store';
import { pdfActions, toolById } from '@/lib/tools';

const props = defineProps<{ files: OpenedFile[]; create?: boolean; dock?: boolean }>();
const inputs = ref([...props.files]);
const current = computed(() => inputs.value[0]);
const create = computed(() => props.create || (!!current.value?.info && current.value.info.type !== 'pdf'));
const first = ['pdf-to-word', 'pdf-to-excel', 'pdf-to-jpg', 'pdf-to-text'];
const choices = computed(() => {
  const preferred = create.value ? (current.value ? [createFrom(current.value)] : []) : first;
  const rank = (id: string) => (preferred.includes(id) ? preferred.indexOf(id) : preferred.length);
  return pdfActions
    .filter((a) => a.path[0] === (create.value ? 'Create PDF' : 'Convert'))
    .flatMap((a) => {
      const tool = toolById(a.id);
      if (!tool || (current.value?.info && !tool.kinds.includes(current.value.info.type))) return [];
      return [{ ...tool, label: a.path.at(-1) }];
    })
    .sort((a, b) => rank(a.id) - rank(b.id));
});
</script>
<template>
  <section class="conversion stack" :class="{ dock, scroll: !dock }">
    <h1>{{ create ? 'Create PDF' : 'Convert PDF' }}</h1>
    <p class="muted">{{ create ? 'Choose what to start with.' : 'Choose a format. Check the layout before saving a copy.' }}</p>
    <FileList
      v-if="!dock && !props.create"
      v-model="inputs"
      :kinds="['pdf', 'document', 'image']"
      title="Start with a PDF, document or picture"
    />
    <div class="formats">
      <button
        v-for="choice in choices"
        :key="choice.id"
        type="button"
        class="btn"
        :disabled="!!current?.error"
        :title="choice.summary"
        @click="openTool(choice.id, inputs)"
      >
        <AppIcon :name="choice.icon" :size="18" />{{ choice.label }}
      </button>
    </div>
    <button v-if="!create" type="button" class="link" @click="openTool('create-pdf')">Create PDF from another file</button>
  </section>
</template>
<style scoped>
.conversion {
  align-content: start;
  max-width: 760px;
  height: 100%;
  margin: auto;
  padding: 28px;
}
.dock {
  padding: 18px;
  height: auto;
}
.dock h1 {
  font-size: 19px;
  padding-right: 32px;
}
.formats {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(150px, 100%), 1fr));
  gap: 8px;
}
.formats .btn {
  justify-content: flex-start;
  min-height: 44px;
  white-space: normal;
  text-align: left;
}
</style>
