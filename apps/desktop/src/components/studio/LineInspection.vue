<script setup lang="ts">
import { onBeforeUnmount, onDeactivated, onMounted, ref, shallowRef, watch } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import { asError } from '@/lib/bridge';
import { invokeDevTool } from '@/lib/devtools';
import type { LogSection } from '@/lib/devtools/files';
import { bytes, plural } from '@/lib/format';
import { useVisible } from '@/lib/shortcuts';
import { sectionLimit, type DocumentCounts, type LineCounts } from '@/lib/studio/lines';

const { file } = defineProps<{ file: OpenedFile }>();
defineEmits<{ close: [] }>();
const counts = shallowRef<LineCounts>({ lines: 0, rejected: 0, numbers: [], tooLong: false });
const one = shallowRef<DocumentCounts>({ records: 0, values: 0, objects: 0, arrays: 0, depth: 0, line: 1, error: '' });
/** One document, and not a value on each line. */
const whole = !/\.(?:jsonl|ndjson)$/i.test(file.name);
const kind = whole ? 'JSON' : 'JSON Lines';
const task = crypto.randomUUID();
let reading = false;
const position = ref(0),
  outcome = ref('');
const changed = 'File changed. Reopen it to check all of it.';
const failed = 'Inspection stopped. Try opening the file again.';
let worker: Worker | undefined;

function stop(message: string) {
  if (outcome.value) return;
  outcome.value = message;
  if (reading) void invokeDevTool('devtools.cancel', { task }).catch(() => {});
  worker?.terminate();
  worker = undefined;
}
const cancel = () => stop('Cancelled. Counts are partial.');

// Wait for the worker to finish each section before requesting another through the broker.
async function read() {
  const offset = position.value;
  try {
    reading = true;
    const part = await invokeDevTool<LogSection>('devtools.logPage', { offset, encoding: 'utf-8', raw: true, task }, [
      file.handle,
    ]);
    reading = false;
    if (!worker) return;
    if (part.total !== file.bytes) return stop(changed);
    const next = part.next;
    // The first offset includes the optional three-byte UTF-8 marker.
    if (!Number.isSafeInteger(next) || next <= offset || next > part.total || next - offset > sectionLimit + (offset ? 0 : 3))
      return stop(failed);
    worker.onmessage = ({ data }: MessageEvent<LineCounts | DocumentCounts>) => {
      if (!worker) return;
      if ('values' in data) {
        one.value = data;
        if (data.error) return stop(`${data.error}. The rest was not checked.`);
      } else counts.value = data;
      if ('tooLong' in data && data.tooLong) return stop(`Line ${data.lines + 1} exceeds 1 MiB. Split it and reopen the file.`);
      position.value = next;
      if (next === file.bytes) stop('Inspection complete.');
      else void read();
    };
    worker.postMessage({ section: part.text, last: next === file.bytes, whole });
  } catch (error) {
    reading = false;
    const issue = asError(error);
    if (issue.code === 'inputChanged') return stop(changed);
    if (issue.code === 'invalidRequest') return stop('Inspection stopped. Use UTF-8 without NUL characters and reopen the file.');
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
  <section class="deck bar" :aria-label="kind + ' inspection'">
    <strong class="clip">{{ file.name }}</strong>
    <span>Read-only · Editor unchanged</span>
    <progress :aria-label="kind + ' checked'" :value="position" :max="file.bytes" />
    <span>{{ bytes(position) }} of {{ bytes(file.bytes) }}</span>
    <span class="grow" />
    <button v-if="!outcome" type="button" @click="cancel">Cancel inspection</button>
    <button v-else type="button" @click="$emit('close')">Dismiss</button>
    <div role="status">{{ outcome || `Checking ${kind}…` }}</div>
    <span v-if="whole"
      >{{ plural(one.records, 'record') }} · {{ plural(one.objects, 'object') }} · {{ plural(one.arrays, 'list') }} ·
      {{ plural(one.values, 'value') }} · {{ plural(one.line, 'line') }} · depth {{ one.depth }}</span
    >
    <span v-else
      >{{ plural(counts.lines, 'line') }} checked · {{ (counts.lines - counts.rejected).toLocaleString() }} accepted ·
      {{ counts.rejected.toLocaleString() }} rejected</span
    >
    <span class="hint"
      >Syntax only · UTF-8 · {{ whole ? 'Stops at the first problem' : 'Up to 1 MiB per line' }} · Up to 256 levels deep</span
    >
    <div v-if="counts.rejected" class="selectable">
      Rejected lines{{ counts.rejected > counts.numbers.length ? ' (first 50)' : '' }}: {{ counts.numbers.join(', ') }}
    </div>
  </section>
</template>
