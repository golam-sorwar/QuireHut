<script setup lang="ts">
/** The small window for a note over other programs. It keeps its words when it closes, however that happens. */
import { onBeforeUnmount, onMounted, ref, useTemplateRef, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import { onQuickClose, quickDraft, quickNote } from '@/lib/bridge';
import { label } from '@/lib/shortcuts';
import { firstLine } from '@/notes/organize';

const text = ref(''),
  busy = ref(true),
  saved = ref(false),
  status = ref(''),
  failure = ref('');
const input = useTemplateRef<HTMLTextAreaElement>('input');
let stop: (() => void) | undefined;
let copy: Awaited<ReturnType<typeof quickDraft>> = null;
let recovered = false;
let pending: Promise<void> | undefined;
let timer: ReturnType<typeof setTimeout> | undefined;

async function checkpoint() {
  if (!copy || !text.value || text.value === copy.text) return;
  try {
    copy = await quickDraft({ text: text.value, revision: copy.revision });
    status.value = copy ? '' : 'Recovery is off.';
  } catch {
    status.value = 'Couldn’t keep a recovery copy. Save this note before leaving.';
  }
}

// Don't wait for a pause in continuous typing. A queued write always takes the newest text.
function queue() {
  timer = undefined;
  pending = (pending ?? Promise.resolve()).then(checkpoint);
}
watch(
  text,
  () => {
    if (busy.value || !copy) return;
    if (!pending) queue();
    else timer ??= setTimeout(queue, 250);
  },
  { flush: 'sync' },
);

// Settings can change while this window is open. Never adopt an unseen copy as our own.
function refresh() {
  if (busy.value || saved.value) return;
  pending = (pending ?? Promise.resolve()).then(async () => {
    try {
      const current = await quickDraft();
      if (current?.revision && current.revision !== copy?.revision) {
        copy = null;
        status.value = 'Another recovery copy was left in place. Save this note before leaving.';
      } else if (!current || !current.revision) {
        copy = current;
        status.value = current ? '' : 'Recovery is off.';
        if (!busy.value) await checkpoint();
      }
    } catch {
      status.value = 'Couldn’t read the recovery copy. It was left in place.';
    }
  });
}

function requestClose() {
  // The current notebook may not be the one that was open when these words were written.
  if (recovered && text.value && !saved.value) {
    failure.value = 'Save or discard this recovered note before closing.';
    input.value?.focus();
  } else void done();
}

async function done(show = false, discard = false) {
  if (busy.value) return;
  busy.value = true;
  failure.value = '';
  clearTimeout(timer);
  timer = undefined;
  const words = discard || saved.value ? '' : text.value;
  try {
    await pending;
    if (words) await checkpoint();
    if (await quickNote(firstLine(words), words, show, copy?.revision ?? '')) {
      text.value = '';
      status.value = '';
    } else {
      saved.value ||= !!words.trim();
      failure.value = saved.value ? 'Note saved. Try closing again to clear the recovery copy.' : 'Try closing again.';
    }
  } catch {
    failure.value = words.trim()
      ? 'Couldn’t keep this note. Copy it, open QuireHut and check the notes folder.'
      : 'Couldn’t clear the recovery copy. Try closing again.';
  } finally {
    busy.value = false;
    input.value?.focus();
  }
}
onMounted(async () => {
  window.addEventListener('focus', refresh);
  try {
    stop = await onQuickClose(requestClose);
  } catch {
    failure.value = 'Use Save or Discard to close this note.';
  }
  try {
    copy = await quickDraft();
    text.value = copy?.text ?? '';
    recovered = !!text.value;
    if (recovered) status.value = 'Recovered quick note.';
    else if (!copy) status.value = 'Recovery is off.';
  } catch {
    status.value = 'Couldn’t read the recovery copy. It was left in place.';
  }
  busy.value = false;
  input.value?.focus();
});
onBeforeUnmount(() => {
  window.removeEventListener('focus', refresh);
  clearTimeout(timer);
  stop?.();
});
</script>
<template>
  <main
    class="quick"
    @keydown.esc.prevent="requestClose"
    @keydown.ctrl.enter.prevent="done()"
    @keydown.meta.enter.prevent="done()"
  >
    <textarea
      ref="input"
      v-model="text"
      :readonly="busy || saved"
      class="input"
      aria-label="Quick note"
      placeholder="Write a note"
      maxlength="50000"
    />
    <p v-if="status && !saved" role="status">{{ status }}</p>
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
      <button v-if="text && !saved" type="button" class="btn quiet" :disabled="busy" @click="done(false, true)">Discard</button>
      <button type="button" class="btn primary" :disabled="busy" :title="label('Mod+Enter')" @click="done()">
        {{ text.trim() && !saved ? 'Save' : 'Close' }}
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
  overflow: auto;
}
textarea {
  flex: 1;
  min-height: 48px;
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
