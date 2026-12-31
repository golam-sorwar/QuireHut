<script setup lang="ts">
import { computed, reactive } from 'vue';
import ModalDialog from '@/components/ModalDialog.vue';
import type { WordEditor } from './editor';
import { aboutOf, impersonal, putAbout } from './privacy';

const { editor } = defineProps<{ editor: WordEditor }>();
const emit = defineEmits<{ close: [] }>();
const { blocks, loaded, ready, change, message } = editor;
const now = computed(() => aboutOf(blocks.value, loaded.value));
const form = reactive({ ...now.value });
const names = [
  ['title', 'Title'],
  ['subject', 'Subject'],
  ['author', 'Author'],
  ['keywords', 'Keywords'],
  ['category', 'Category'],
  ['remarks', 'Remarks'],
  ['changedBy', 'Last changed by'],
  ['company', 'Company'],
  ['manager', 'Manager'],
] as const;
const changed = computed(() => JSON.stringify({ ...form }) !== JSON.stringify(now.value));
/** As many bytes as a Word copy takes for each detail. */
const long = computed(() => names.find(([key]) => new TextEncoder().encode(form[key]).length > 1024)?.[1]);
function apply() {
  if (!changed.value || long.value || !ready.value) return;
  const next = { ...form };
  for (const [key] of names) next[key] = next[key].trim();
  change(putAbout(blocks.value, next));
  message.value = 'Document details changed. Save a Word copy to keep them.';
  emit('close');
}
</script>
<template>
  <ModalDialog title="Document details" @close="emit('close')">
    <div class="scroll body">
      <slot />
      <form v-if="loaded?.about" id="word-details" @submit.prevent="apply">
        <label v-for="[key, name] of names" :key="key"
          >{{ name }}<input v-model="form[key]" class="input" type="text" maxlength="1024" :disabled="!ready"
        /></label>
        <p v-if="now.custom">
          {{
            form.custom
              ? (now.custom === 1 ? 'One other detail was' : now.custom + ' other details were') +
                ' added by another program. They can be kept or removed, not changed.'
              : 'The other details will be removed.'
          }}
          <button v-if="form.custom" type="button" class="btn quiet" @click="form.custom = 0">Remove them</button>
        </p>
      </form>
      <p v-if="long" role="alert">{{ long }} is too long. Use up to 1,024 characters.</p>
      <p v-if="loaded?.about">
        These details are saved in the Word copy. The original stays unchanged. Names beside comments and suggestions are not
        details, and stay.
      </p>
    </div>
    <div class="actions">
      <button v-if="loaded?.about" type="button" class="btn" :disabled="!ready" @click="Object.assign(form, impersonal(form))">
        Clear personal details
      </button>
      <button type="button" class="btn" @click="emit('close')">{{ changed ? 'Cancel' : 'Close' }}</button>
      <button v-if="loaded?.about" form="word-details" class="btn primary" :disabled="!changed || !!long || !ready">Apply</button>
    </div>
  </ModalDialog>
</template>
<style scoped>
.body {
  max-height: min(60vh, 460px);
  overflow: auto;
}
form {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 8px 12px;
  margin-block: 12px;
}
form p {
  grid-column: 1 / -1;
}
label {
  display: grid;
  gap: 4px;
}
</style>
