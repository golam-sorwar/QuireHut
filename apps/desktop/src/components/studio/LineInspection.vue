<script setup lang="ts">
import { onBeforeUnmount, onDeactivated, onMounted, ref, shallowRef, watch } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import { asError } from '@/lib/bridge';
import { invokeDevTool } from '@/lib/devtools';
import type { LogSection } from '@/lib/devtools/files';
import { bytes, plural } from '@/lib/format';
import { useVisible } from '@/lib/shortcuts';
import { sectionLimit, type LineCounts } from '@/lib/studio/lines';

const { file } = defineProps<{ file: OpenedFile }>();
defineEmits<{ close: [] }>();
const counts = shallowRef<LineCounts>({ lines: 0, rejected: 0, numbers: [], tooLong: false });
const position = ref(0),
  outcome = ref('');
const changed = 'File changed. Reopen it to check all lines.';
const failed = 'Inspection stopped. Try opening the file again.';
let worker: Worker | undefined;

function stop(message: string) {
  if (outcome.value) return;
  outcome.value = message;
  worker?.terminate();
  worker = undefined;
}
const cancel = () => stop('Cancelled. Counts are partial.');

// Wait for the worker to finish each section before requesting another through the broker.
async function read() {
  const offset = position.value;
  try {
    const part = await invokeDevTool<LogSection>('devtools.logPage', { offset, encoding: 'utf-8' }, [file.handle]);
    if (!worker) return;
    if (part.total !== file.bytes) return stop(changed);
    const next = part.next;
    // The first offset includes the optional three-byte UTF-8 marker.
    if (!Number.isSafeInteger(next) || next <= offset || next > part.total || next - offset > sectionLimit + (offset ? 0 : 3))
      return stop(failed);
    worker.onmessage = ({ data }: MessageEvent<LineCounts>) => {
      if (!worker) return;
      counts.value = data;
      if (data.tooLong) return stop(`Line ${data.lines + 1} exceeds 1 MiB. Split it and reopen the file.`);
      position.value = next;
      if (next === file.bytes) stop('Inspection complete.');
      else void read();
    };
    worker.postMessage({ section: part.text, last: next === file.bytes });
  } catch (error) {
    const issue = asError(error);
    if (issue.code === 'inputChanged') return stop(changed);
    if (issue.code === 'invalidRequest') {
      if (issue.detail.includes('exceeds 1 MiB')) return stop('A section exceeds 1 MiB. Split long records and reopen the file.');
      return stop('Inspection stopped. Use UTF-8 without NUL characters and reopen the file.');
    }
    stop(failed);
  }
}

const visible = useVisible();
onMounted(() => {
  if (!visible.value) return cancel();
  try {
    worker = new Worker(new URL('../../lib/studio/worker.ts', import.meta.url), { type: 'module' });
    worker.onerror = worker.onmessageerror = () => stop(failed);
    void read();
  } catch {
    stop('Could not start the local processor.');
  }
});
watch(visible, (on) => {
  if (!on) cancel();
});
onDeactivated(cancel);
onBeforeUnmount(cancel);
</script>

<template>
  <section class="deck bar" aria-label="JSON Lines inspection">
    <strong class="clip">{{ file.name }}</strong>
    <span>Read-only · Editor unchanged</span>
    <progress aria-label="JSON Lines checked" :value="position" :max="file.bytes" />
    <span>{{ bytes(position) }} of {{ bytes(file.bytes) }}</span>
    <span class="grow" />
    <button v-if="!outcome" type="button" @click="cancel">Cancel inspection</button>
    <button v-else type="button" @click="$emit('close')">Dismiss</button>
    <div role="status">{{ outcome || 'Checking JSON Lines…' }}</div>
    <span
      >{{ plural(counts.lines, 'line') }} checked · {{ (counts.lines - counts.rejected).toLocaleString() }} accepted ·
      {{ counts.rejected.toLocaleString() }} rejected</span
    >
    <span class="hint">Syntax only · UTF-8 · 1 MiB per section · Up to 256 levels deep</span>
    <div v-if="counts.rejected" class="selectable">
      Rejected lines{{ counts.rejected > counts.numbers.length ? ' (first 50)' : '' }}: {{ counts.numbers.join(', ') }}
    </div>
  </section>
</template>
