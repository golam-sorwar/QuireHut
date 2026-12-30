<script setup lang="ts">
import { computed, ref, shallowRef, onMounted, onBeforeUnmount, watch } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { Warning } from '@/bindings/Warning';
import { call, asError } from '@/lib/bridge';
import { explain, note } from '@/lib/format';
import { pageList, pagesText } from '@/lib/print';
import type { Block } from './review';
const props = defineProps<{ file?: OpenedFile; revision: string; comments: boolean; blocks: Block[]; saving?: boolean }>();
const emit = defineEmits<{ close: []; save: [selection: { pages: number[]; pageCount: number }] }>();
const current = shallowRef<{ page: number; count: number; image: string; warnings: Warning[] }>(),
  snapshot = shallowRef<Block[]>(),
  busy = ref(false),
  problem = ref('');
const stale = computed(() => snapshot.value !== props.blocks);
const range = ref('');
const field = ref<HTMLInputElement>();
const choosing = computed(() => !!range.value.trim());
defineExpose({ choosing, focus: () => field.value?.focus() });
watch(
  () => props.blocks,
  () => (range.value = ''),
);
const selected = computed(() => {
  const count = current.value?.count;
  // An empty print range means every page. A partial copy always needs explicit numbers.
  if (!count || stale.value || !choosing.value || !/^[\d,\s-]+$/.test(range.value)) return;
  return pageList(range.value, count)?.sort((a, b) => a - b);
});
const canSave = computed(() => selected.value?.length && !busy.value && !props.saving && !problem.value);
function save() {
  if (!canSave.value || !current.value || !selected.value) return;
  emit('save', { pages: selected.value.map((i) => i + 1), pageCount: current.value.count });
}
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
    <form @submit.prevent="save">
      <label
        >PDF pages to save
        <input
          ref="field"
          v-model="range"
          class="input"
          aria-label="PDF pages to save"
          maxlength="256"
          placeholder="1, 3-5"
          :disabled="(!!current && stale) || saving"
          :aria-invalid="!!current && choosing && !selected"
        />
      </label>
      <p role="status" class="muted">
        <template v-if="selected"
          >Keep {{ pagesText(selected) }} in document order. Page numbers and contents still refer to the full document.</template
        >
        <template v-else-if="choosing && current">Use numbers from 1 to {{ current.count }} and ranges like 1-3.</template>
        <template v-else>Use the page positions in this preview, not the numbers printed on the pages.</template>
      </p>
      <button type="submit" class="btn" :disabled="!canSave">Save chosen pages as PDF</button>
    </form>
    <template v-if="current"
      ><img :alt="'PDF preview, page ' + current.page" :src="'data:image/png;base64,' + current.image" />
      <p v-for="(item, i) of current.warnings" :key="i" class="muted">{{ note(item) }}</p></template
    >
  </aside>
</template>
<style scoped>
.pages {
  padding: 16px;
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
  gap: 8px;
  flex-wrap: wrap;
  justify-content: space-between;
  margin-bottom: 8px;
}
h2 {
  font-size: 14px;
}
img {
  display: block;
  width: 100%;
  border: 1px solid var(--line);
  margin-top: 12px;
}
p {
  margin: 8px 0;
  overflow-wrap: anywhere;
}
@container (max-width:740px) {
  .pages {
    width: 100%;
    max-height: 40%;
  }
}
</style>
