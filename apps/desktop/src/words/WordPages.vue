<script setup lang="ts">
import { computed, ref, shallowRef, onMounted, onBeforeUnmount } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { Warning } from '@/bindings/Warning';
import { call, asError } from '@/lib/bridge';
import { explain, note } from '@/lib/format';
import type { Block } from './review';
const props = defineProps<{ file?: OpenedFile; revision: string; comments: boolean; blocks: Block[] }>();
const emit = defineEmits<{ close: [] }>();
const current = shallowRef<{ page: number; count: number; image: string; warnings: Warning[] }>(),
  snapshot = shallowRef<Block[]>(),
  busy = ref(false),
  problem = ref('');
const stale = computed(() => snapshot.value !== props.blocks);
let active = true;
async function load(page = 1) {
  if (busy.value) return;
  busy.value = true;
  problem.value = '';
  const blocks = props.blocks;
  try {
    const result = (await call('runTool', {
      kind: 'words.pages',
      handles: props.file ? [props.file.handle] : [],
      params: { blocks, revision: props.revision, comments: props.comments, page },
    })) as NonNullable<typeof current.value>;
    if (active) {
      snapshot.value = blocks;
      current.value = result;
    }
  } catch (e) {
    const info = explain(asError(e));
    problem.value = info.title + ' ' + info.next;
  } finally {
    busy.value = false;
  }
}
onMounted(() => void load());
onBeforeUnmount(() => (active = false));
</script>
<template>
  <aside aria-label="PDF layout" class="pages scroll" tabindex="-1" @keydown.esc.stop.prevent="emit('close')">
    <header>
      <h2>PDF layout</h2>
      <button class="btn quiet" @click="emit('close')">Close</button>
    </header>
    <p class="muted">Proposed text, as exported to PDF. Word may wrap lines differently.</p>
    <div v-if="current" class="tools">
      <button class="btn" :disabled="busy || stale || current.page === 1" @click="load(current.page - 1)">Previous</button>
      <span>{{ current.page }} of {{ current.count }}</span>
      <button class="btn" :disabled="busy || stale || current.page === current.count" @click="load(current.page + 1)">
        Next
      </button>
    </div>
    <div role="status">
      <span v-if="busy">Preparing the page…</span><span v-else-if="problem">{{ problem }}</span
      ><span v-else-if="stale">The document has changed.</span>
    </div>
    <button v-if="!busy && (stale || problem)" class="btn" @click="load(current?.page)">Update preview</button>
    <template v-if="current"
      ><img :alt="'PDF preview, page ' + current.page" :src="'data:image/png;base64,' + current.image" />
      <p v-for="(item, i) of current.warnings" :key="i" class="muted">{{ note(item) }}</p></template
    >
  </aside>
</template>
<style scoped>
.pages {
  padding: 14px;
  background: var(--panel);
  overflow: auto;
  width: 39%;
  border-left: 1px solid var(--line);
  font-size: 13px;
}
header,
.tools {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-wrap: wrap;
  justify-content: space-between;
  margin-bottom: 8px;
}
h2 {
  font-size: 15px;
}
img {
  display: block;
  width: 100%;
  border: 1px solid var(--line);
  margin-top: 12px;
}
p {
  margin: 8px 0;
}
@container (max-width:740px) {
  .pages {
    width: 100%;
    max-height: 40%;
  }
}
</style>
