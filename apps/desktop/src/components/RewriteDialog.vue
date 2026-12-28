<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, useId, useTemplateRef, watch } from 'vue';
import ModalDialog from './ModalDialog.vue';
import AppIcon from './AppIcon.vue';
import { copyText } from '@/lib/clipboard';
import { featureReady } from '@/lib/features';
import { useVisible } from '@/lib/shortcuts';
import {
  changedDetails,
  previewRewrite,
  resultLimit,
  reviewIssue,
  wordDiff,
  type RewriteRequest,
  type WritingSelection,
} from '@/lib/writing';

const props = defineProps<{ selection: WritingSelection }>();
const emit = defineEmits<{ close: [] }>();
const visible = useVisible();
const enabled = computed(() => visible.value && featureReady('writing-assistant'));
const action = ref<RewriteRequest['action']>('rewrite'),
  result = ref<string | null>(null);
const working = ref(false),
  stale = ref(false),
  status = ref('');
const suggestion = useTemplateRef<HTMLTextAreaElement>('suggestion');
const privacyHint = useId();
const copyOnly = computed(() => result.value !== null && props.selection.canReplace?.(result.value) === false);
const issue = computed(() => reviewIssue(props.selection.text));
const changes = computed(() =>
  result.value === null || result.value.length > resultLimit ? [] : changedDetails(props.selection.text, result.value),
);
const diffParts = computed(() =>
  result.value === null || result.value.length > resultLimit ? [] : wordDiff(props.selection.text, result.value),
);
let request: AbortController | null = null;
function cancel() {
  request?.abort();
  request = null;
  working.value = false;
}
function close() {
  cancel();
  result.value = null;
  emit('close');
}
function invalidate() {
  if (working.value) cancel();
  stale.value = true;
}
watch(
  enabled,
  (on) => {
    if (!on) close();
  },
  { flush: 'sync' },
);
watch(
  () => props.selection.current(),
  (current) => {
    if (!current) invalidate();
  },
  { flush: 'sync' },
);
function onWindowBlur() {
  if (working.value) cancel();
}
function onWindowFocus() {
  if (!props.selection.current()) invalidate();
}
onMounted(() => {
  window.addEventListener('blur', onWindowBlur);
  window.addEventListener('focus', onWindowFocus);
});
onBeforeUnmount(() => {
  window.removeEventListener('blur', onWindowBlur);
  window.removeEventListener('focus', onWindowFocus);
  cancel();
});
async function generate() {
  if (working.value || !enabled.value || issue.value || stale.value) return;
  if (!props.selection.current()) return invalidate();
  const controller = new AbortController();
  request = controller;
  working.value = true;
  status.value = '';
  try {
    const reply = await previewRewrite({ text: props.selection.text, action: action.value }, controller.signal);
    if (controller.signal.aborted || !enabled.value) return;
    if (!props.selection.current()) return invalidate();
    result.value = reply;
    void nextTick(() => {
      if (enabled.value && !stale.value && result.value !== null) suggestion.value?.focus();
    });
  } catch {
    if (!controller.signal.aborted) status.value = 'No suggestion was created. Your draft is unchanged.';
  } finally {
    if (request === controller) cancel();
  }
}
function replace() {
  const text = result.value;
  if (copyOnly.value || !text?.trim() || text.length > resultLimit || working.value || stale.value || !enabled.value) return;
  if (!props.selection.current() || !props.selection.replace(text)) return invalidate();
  close();
}
async function copy() {
  if (!enabled.value || !result.value) return;
  const copied = await copyText(result.value).catch(() => false);
  status.value = copied ? 'Copied' : 'Select the suggestion and copy it manually.';
}
</script>
<template>
  <ModalDialog class="rewrite" title="Rewrite selection" @close="close">
    <div :id="privacyHint" class="row hint">
      <span class="engine-badge"><AppIcon name="lock" :size="14" />Offline Rules</span>
      <span>English rules only. Your words stay on this device.</span>
    </div>
    <template v-if="!issue">
      <label class="row"
        ><span class="label">Action</span>
        <select
          v-model="action"
          class="select grow"
          :disabled="working || stale"
          @change="
            result = null;
            status = '';
          "
        >
          <option value="rewrite">Rephrase</option>
          <option value="shorten">Shorten</option>
        </select></label
      >
      <div class="review">
        <div class="field">
          <span class="label">Selected text</span>
          <p class="original scroll" dir="auto" tabindex="0" role="region" aria-label="Selected text">{{ selection.text }}</p>
        </div>
        <label v-if="result !== null" class="field"
          ><span class="label">Suggestion · edit before replacing</span>
          <textarea
            ref="suggestion"
            v-model="result"
            class="input"
            dir="auto"
            aria-label="Suggestion"
            rows="5"
            spellcheck="false"
            autocomplete="off"
            :disabled="working"
            @input="status = ''"
          />
        </label>
      </div>
      <div v-if="diffParts.length" class="word-diff scroll" role="region" aria-label="Word-level diff">
        <template v-for="(part, idx) in diffParts" :key="idx">
          <del v-if="part.kind === 'del'">{{ part.text }}</del>
          <ins v-else-if="part.kind === 'ins'">{{ part.text }}</ins>
          <span v-else>{{ part.text }}</span>
        </template>
      </div>
      <p v-if="result !== null && result.length > resultLimit" class="bad" role="alert">
        Shorten the suggestion before replacing.
      </p>
      <p v-else-if="copyOnly" class="hint" role="status">
        Copy the suggestion and review the Markdown formatting before pasting it.
      </p>
      <p v-else-if="result === selection.text" class="hint">No changes suggested. You can edit the suggestion yourself.</p>
      <div v-if="changes.length" class="details hint scroll" tabindex="0" role="region" aria-label="Details to check">
        Check these details before replacing
        <bdi v-for="word in changes.slice(0, 12)" :key="word">{{ word }}</bdi><span v-if="changes.length > 12"
          >and {{ changes.length - 12 }} more. Compare the full text above.</span
        >
      </div>
    </template>
    <p v-if="issue" class="bad" role="alert">{{ issue }}</p>
    <p v-if="stale" role="alert" class="bad">
      The selection is no longer available for replacement.
      {{ result ? 'Copy the suggestion instead.' : 'Select the passage again.' }}
    </p>
    <p role="status" v-if="working || status" class="hint">{{ working ? 'Preparing suggestion…' : status }}</p>
    <div class="actions">
      <button type="button" class="btn quiet" @click="close">Cancel</button>
      <button
        v-if="!stale && !issue"
        type="button"
        class="btn"
        :class="{ primary: result === null }"
        :autofocus="result === null"
        :aria-describedby="privacyHint"
        :disabled="working"
        @click="generate"
      >
        {{ result === null ? 'Generate' : 'Try again' }}
      </button>
      <template v-if="result !== null">
        <button type="button" class="btn" :disabled="working || !result" @click="copy">Copy</button>
        <button
          v-if="!stale && !copyOnly"
          type="button"
          class="btn primary"
          :disabled="working || !result.trim() || result === selection.text || result.length > resultLimit"
          @click="replace"
        >
          Replace
        </button>
      </template>
    </div>
  </ModalDialog>
</template>
<style scoped>
.rewrite {
  grid-template-columns: minmax(0, 1fr);
  grid-template-rows: minmax(0, 1fr);
  padding: clamp(8px, 3vw, 24px);
}
.rewrite :deep(.dialog) {
  width: min(670px, 100%);
  padding: clamp(12px, 3vw, 22px);
  grid-template-columns: minmax(0, 1fr);
}
.review {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(240px, 100%), 1fr));
  gap: 14px;
}
.original {
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  max-height: 12em;
  padding: 12px;
  background: var(--sunken);
  border-radius: var(--r);
  user-select: text;
}
.details {
  max-height: 6em;
  overflow-wrap: anywhere;
}
.engine-badge {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  padding: 2px 8px;
  border-radius: 999px;
  font-weight: 600;
  color: var(--accent);
  background: var(--accent-tint, var(--sunken));
}
.word-diff {
  padding: 10px 12px;
  background: var(--sunken);
  border-radius: var(--r);
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  max-height: 9em;
  line-height: 1.5;
}
.word-diff del {
  background: var(--warn-tint);
  color: var(--warn);
  text-decoration: line-through;
  border-radius: var(--r-s);
  padding: 0 2px;
}
.word-diff ins {
  background: var(--accent-tint, var(--sunken));
  color: var(--accent);
  text-decoration: underline;
  text-underline-offset: 2px;
  font-weight: 600;
  border-radius: var(--r-s);
  padding: 0 2px;
}
.details bdi {
  display: inline-block;
  max-width: 100%;
  margin: 2px 3px;
  padding: 2px 5px;
  color: var(--warn);
  background: var(--warn-tint);
  border-radius: var(--r-s);
}
</style>
