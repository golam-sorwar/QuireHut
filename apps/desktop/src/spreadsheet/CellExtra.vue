<script setup lang="ts">
import { computed, ref } from 'vue';
import ModalDialog from '@/components/ModalDialog.vue';
/** The link or the comment of one cell. An empty field takes it away. */
const props = defineProps<{ kind: 'link' | 'comment'; address: string; value: string; busy?: boolean }>();
const emit = defineEmits<{ save: [text: string]; close: [] }>();
const text = ref(props.value);
const words = computed(() => (props.kind === 'link' ? ['Link', 'link'] : ['Comment', 'comment']));
/** What people type most: an address without its beginning, or a cell of this workbook. */
function complete(entry: string): string {
  const s = entry.trim();
  if (props.kind === 'comment') return entry.trimEnd();
  if (!s || /^(https?:\/\/|mailto:|#)/i.test(s)) return s;
  if (/^[^\s@/]+@[^\s@/]+\.[^\s@/]+$/.test(s)) return 'mailto:' + s;
  if (/^('[^']+'|[^\s!'/.]+)!\$?[a-z]{1,3}\$?\d+(:\$?[a-z]{1,3}\$?\d+)?$/i.test(s)) return '#' + s;
  return /^[^\s/:]+\.[^\s/:]{2,}(:\d+)?([/?#]\S*)?$/.test(s) ? 'https://' + s : s;
}
const problem = computed(() => {
  const s = complete(text.value);
  if (props.kind === 'comment') return s.length > 8000 ? 'A comment can have up to 8,000 characters.' : '';
  if (!s || (/^(https?:\/\/|mailto:)\S+$/i.test(s) && s.length <= 2048) || /^#./.test(s)) return '';
  return 'Enter a web address, an email address or a place such as Sheet1!A1.';
});
const tried = ref(false);
function save() {
  tried.value = true;
  if (!problem.value) emit('save', complete(text.value));
}
</script>
<template>
  <ModalDialog :title="words[0] + ' · ' + address" @close="emit('close')">
    <form class="stack" @submit.prevent="save">
      <label v-if="kind === 'link'"
        >Address<input
          v-model="text"
          class="input"
          maxlength="2100"
          placeholder="example.com or Sheet1!A1"
          aria-label="Link address"
          :aria-invalid="tried && !!problem"
          aria-describedby="cell-extra-problem"
      /></label>
      <label v-else
        >Comment<textarea
          v-model="text"
          class="input"
          rows="5"
          maxlength="8000"
          aria-label="Comment text"
          @keydown.ctrl.enter.prevent="save"
          @keydown.meta.enter.prevent="save"
        />
      </label>
      <p v-if="tried && problem" id="cell-extra-problem" role="alert">{{ problem }}</p>
      <div class="row">
        <button v-if="value" type="button" class="btn quiet" :disabled="busy" @click="emit('save', '')">
          Remove {{ words[1] }}
        </button>
        <button type="button" class="btn" @click="emit('close')">Cancel</button>
        <button class="btn primary" :disabled="busy || (!value && !text.trim())">Save {{ words[1] }}</button>
      </div>
    </form>
  </ModalDialog>
</template>
