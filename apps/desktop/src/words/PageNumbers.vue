<script setup lang="ts">
import { computed, reactive } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import { numberFormats, numberLooks, numberWord, type Numbers } from './edges';
/** Where the page numbers stand and how they count. */
const props = defineProps<{ now?: Numbers | undefined }>();
const emit = defineEmits<{ apply: [numbers: Numbers]; remove: []; close: [] }>();
const draft = reactive<Numbers>(
  props.now
    ? { ...props.now }
    : { part: 'footers', side: 'middle', look: 'plain', format: 'decimal', from: undefined, skipFirst: false },
);
const sample = (look: keyof typeof numberLooks) => {
  const [before, between] = numberLooks[look],
    n = numberWord(draft.from ?? 1, draft.format);
  return before + n + (between ? between + '5' : '');
};
const problem = computed(() =>
  draft.from === undefined || (Number.isInteger(draft.from) && draft.from >= 0 && draft.from <= 32766)
    ? ''
    : 'Choose a whole number from 0 to 32,766.',
);
function first(e: Event) {
  const n = (e.target as HTMLInputElement).valueAsNumber;
  draft.from = (e.target as HTMLInputElement).value === '' ? undefined : n;
}
const known = computed(() => numberFormats.some(([id]) => id === draft.format));
</script>
<template>
  <Teleport to="body">
    <ModalDialog title="Page numbers" @close="emit('close')">
      <form class="stack" data-studio="document" novalidate @submit.prevent="!problem && emit('apply', { ...draft })">
        <div class="pair">
          <label class="stack"
            >Place
            <select v-model="draft.part" class="select">
              <option value="footers">Bottom of the page</option>
              <option value="headers">Top of the page</option>
            </select>
          </label>
          <label class="stack"
            >Side
            <select v-model="draft.side" class="select">
              <option value="left">Left</option>
              <option value="middle">Middle</option>
              <option value="right">Right</option>
              <option value="outside">Outside, for a book</option>
            </select>
          </label>
          <label class="stack"
            >Look
            <select v-model="draft.look" class="select">
              <option v-for="(_, id) in numberLooks" :key="id" :value="id">{{ sample(id) }}</option>
            </select>
          </label>
          <label class="stack"
            >Counted as
            <select v-model="draft.format" class="select">
              <option v-for="[id, label] in numberFormats" :key="id" :value="id">{{ label }}</option>
              <option v-if="!known" :value="draft.format">As in the file</option>
            </select>
          </label>
          <label class="stack"
            >Start with
            <input class="input" type="number" min="0" step="1" placeholder="1" :value="draft.from ?? ''" @input="first" />
          </label>
        </div>
        <label class="row"><input v-model="draft.skipFirst" type="checkbox" /> No number on the first page</label>
        <p v-if="problem" role="alert">{{ problem }}</p>
        <div class="row">
          <button v-if="now" type="button" class="btn" @click="emit('remove')">
            <AppIcon name="trash" :size="16" />Remove numbers
          </button>
          <span class="grow" />
          <button type="button" class="btn" @click="emit('close')">Cancel</button>
          <button type="submit" class="btn primary" :disabled="!!problem">
            <AppIcon name="check" :size="16" />{{ now ? 'Change' : 'Add numbers' }}
          </button>
        </div>
      </form>
    </ModalDialog>
  </Teleport>
</template>
<style scoped>
.pair {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(170px, 1fr));
  gap: 8px;
}
</style>
