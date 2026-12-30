<script setup lang="ts">
import { ref, watch } from 'vue';
import type { mailParts } from '@/lib/mailParts';

const props = defineProps<{ raw: string }>();
const tree = ref<ReturnType<typeof mailParts> | null>(null);
const status = ref('');

watch(
  () => props.raw,
  (raw, _, onCleanup) => {
    tree.value = null;
    if (raw.length > 1_000_000) {
      status.value = 'Too large for the outline. See the raw message below.';
      return;
    }
    const failed = 'Could not read the parts. See the raw message below.';
    status.value = 'Reading parts…';
    let worker: Worker;
    try {
      worker = new Worker(new URL('../lib/mailParts.worker.ts', import.meta.url), { type: 'module' });
    } catch {
      status.value = failed;
      return;
    }
    const stop = () => {
      clearTimeout(timer);
      worker.onmessage = worker.onerror = null;
      worker.terminate();
    };
    const fail = () => {
      stop();
      status.value = failed;
    };
    const timer = setTimeout(fail, 2000);
    onCleanup(stop);
    worker.onerror = fail;
    worker.onmessage = ({ data }: MessageEvent<ReturnType<typeof mailParts> | null>) => {
      stop();
      tree.value = data;
      status.value = !data ? failed : data.partial ? 'The outline may be incomplete. Check the raw message below.' : '';
    };
    try {
      worker.postMessage(raw);
    } catch {
      fail();
    }
  },
  { immediate: true },
);
</script>

<template>
  <section class="card stack" aria-label="MIME parts">
    <h3>MIME parts</h3>
    <p v-if="status" class="hint" role="status">{{ status }}</p>
    <ul v-if="tree" class="selectable">
      <li v-for="part in tree.rows" :key="part.path" :style="{ paddingInlineStart: `${part.path.split('.').length - 1}ch` }">
        <code>{{ part.path }} {{ part.type }}</code>
        <span v-if="part.disposition"> · {{ part.disposition }}</span>
        <span v-if="part.encoding"> · {{ part.encoding }}</span>
      </li>
    </ul>
  </section>
</template>

<style scoped>
h3,
ul {
  margin: 0;
}
h3 {
  font-size: var(--text-l);
}
ul {
  list-style: none;
  padding: 0;
  overflow-wrap: anywhere;
  line-height: 1.6;
}
</style>
