<script setup lang="ts">
import { onBeforeUnmount, ref, watch } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import ModalDialog from '@/components/ModalDialog.vue';
import { asError, call } from '@/lib/bridge';
import type { LogSection } from '@/lib/devtools/files';
import { explain } from '@/lib/format';
import { rememberOrigin, toWord } from '@/lib/sendTo/route';
import { activeId } from '@/lib/store';
import { incomingLines } from './clean';

const props = defineProps<{ file: OpenedFile; disabled: boolean }>();
const show = ref(false),
  busy = ref(false),
  problem = ref('');
const button = ref<HTMLButtonElement>();
let epoch = 0;
function close() {
  epoch++;
  show.value = busy.value = false;
  problem.value = '';
}
watch([activeId, () => props.file], close, { flush: 'sync' });
onBeforeUnmount(close);

async function openCopy() {
  if (busy.value) return;
  const { file } = props;
  const smaller = 'Split the text into files of up to 2 MiB and 10,000 paragraphs each.';
  if (file.bytes > 2 << 20) {
    problem.value = smaller;
    return;
  }
  const request = ++epoch;
  busy.value = true;
  problem.value = '';
  try {
    let offset = 0,
      breaks = 0,
      text = '';
    // The broker checks the file identity before and after each section. Never copy text from the rendered PDF.
    while (offset < file.bytes) {
      const part = (await call('runTool', {
        kind: 'devtools.logPage',
        handles: [file.handle],
        params: { encoding: 'utf-8', offset },
      })) as LogSection;
      if (request !== epoch) return;
      if (part.total !== file.bytes || !Number.isSafeInteger(part.next) || part.next <= offset || part.next > part.total) {
        problem.value = 'Could not read the whole file. Reopen it and try again.';
        return;
      }
      text += part.text;
      offset = part.next;
      breaks += part.lines;
      if (breaks >= 10_000) {
        problem.value = smaller;
        return;
      }
    }
    if (!text) {
      problem.value = 'This file is empty. Start a new document instead.';
      return;
    }
    const lines = incomingLines(text, 'selection');
    if (!lines.length) {
      problem.value = 'There is too much text for one Word copy. Split the file and try again.';
      return;
    }
    if (lines.join('\n') !== text.replace(/\r\n?/g, '\n')) {
      problem.value = 'Word cannot keep some characters in this file. Remove them from a copy and try again.';
      return;
    }
    const origin = { id: activeId.value, focus: button.value };
    toWord({ name: file.name.replace(/\.txt$/i, ' (copy).docx'), blocks: lines.map((text) => ({ text, locked: false })) });
    rememberOrigin(origin);
  } catch (e) {
    if (request !== epoch) return;
    const error = asError(e);
    const { title, next } = explain(error);
    problem.value =
      error.code === 'invalidRequest' && error.detail.includes('exceeds 1 MiB')
        ? 'A section of text exceeds 1 MiB. Split long lines and try again.'
        : `${title} ${next}`;
  } finally {
    if (request === epoch) busy.value = false;
  }
}
</script>
<template>
  <button ref="button" type="button" class="btn" aria-haspopup="dialog" :disabled="disabled" @click="show = true">
    Edit as Word
  </button>
  <Teleport to="body">
    <ModalDialog v-if="show" title="Open a Word copy?" @close="close">
      <p>Each line of plain text becomes a paragraph. Spacing and page breaks may change. The original stays unchanged.</p>
      <p v-if="problem" role="alert">{{ problem }}</p>
      <div class="actions">
        <button type="button" class="btn quiet" @click="close">Cancel</button>
        <button type="button" class="btn primary" :disabled="busy" @click="openCopy">
          {{ busy ? 'Reading…' : 'Open copy' }}
        </button>
      </div>
    </ModalDialog>
  </Teleport>
</template>
