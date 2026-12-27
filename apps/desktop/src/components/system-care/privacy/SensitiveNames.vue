<script setup lang="ts">
import { computed, ref, shallowRef, watch, onBeforeUnmount } from 'vue';
import type { SystemCareContext } from '@/lib/system-care/contract';
import { sensitiveNames, type NameHint } from '@/lib/system-care/privacy/sensitive';
import { call } from '@/lib/bridge';
import { bytes, plural } from '@/lib/format';
import CareIcon from '../CareIcon.vue';
import AppIcon from '@/components/AppIcon.vue';
import ShareInspection from './ShareInspection.vue';
import PdfTextReview from './PdfTextReview.vue';

const props = defineProps<{ context: SystemCareContext }>();
const status = ref<'idle' | 'picking' | 'checking' | 'unavailable' | 'stopped'>('idle');
const result = shallowRef<ReturnType<typeof sensitiveNames>>();
const reveal = ref(false);
const category = ref('');
const selected = shallowRef<NameHint>();
const offset = ref(0);
const pageSize = 10;
const groups = computed(() => {
  const count = new Map<string, number>();
  for (const entry of result.value?.entries ?? []) count.set(entry.category, (count.get(entry.category) ?? 0) + 1);
  return [...count].map(([label, total]) => ({ label, total }));
});
const visible = computed(() => {
  if (!reveal.value || !result.value) return [];
  if (category.value === 'other') return result.value.other;
  return result.value.entries.filter((entry) => !category.value || entry.category === category.value);
});
const page = computed(() => visible.value.slice(offset.value, offset.value + pageSize));
watch(
  [category, reveal],
  () => {
    offset.value = 0;
    selected.value = undefined;
  },
  { flush: 'sync' },
);
watch(
  offset,
  () => {
    selected.value = undefined;
  },
  { flush: 'sync' },
);
let request = 0;
let running = '';
function clear() {
  request++;
  if (running) void call('cancelSystemCare', { id: running }).catch(() => {});
  running = '';
  result.value = undefined;
  reveal.value = false;
  category.value = '';
  selected.value = undefined;
  status.value = 'idle';
}
watch([() => props.context.visible, () => props.context.tabId, () => props.context.revision], clear, { flush: 'sync' });
onBeforeUnmount(clear);
async function inspect() {
  if (!props.context.visible || props.context.busy || running || status.value === 'picking') return;
  clear();
  const mine = ++request;
  status.value = 'picking';
  let grant = '';
  let matches: ReturnType<typeof sensitiveNames> | undefined;
  try {
    const folder = await call('pickCareFolder');
    if (!folder) return;
    grant = folder.grant;
    if (request !== mine) return;
    if (!folder.folder || !grant) {
      status.value = 'unavailable';
      return;
    }
    running = props.context.tabId + '-privacy-' + mine;
    status.value = 'checking';
    const snapshot = await call('systemCare', { id: running, grant, recursive: false });
    if (request !== mine) return;
    if (!snapshot.folder) status.value = 'unavailable';
    else matches = sensitiveNames(snapshot.folder);
  } catch {
    if (request === mine) status.value = 'unavailable';
  } finally {
    if (grant)
      await call('forgetCareFolder', { grant }).catch(() => {
        if (request === mine) status.value = 'unavailable';
      });
    if (request === mine) {
      running = '';
      if (status.value !== 'unavailable') {
        result.value = matches;
        status.value = 'idle';
      }
    }
  }
}
</script>
<template>
  <section class="care-card" data-testid="sc-private-names">
    <div class="care-actions">
      <CareIcon name="privacy" class="art" />
      <div class="grow">
        <h3>Which files might be private?</h3>
        <p class="hint">Checks up to 100 top-level entries by name only. Files and subfolders stay closed.</p>
      </div>
      <button
        v-if="status === 'checking'"
        class="btn"
        type="button"
        @click="
          clear();
          status = 'stopped';
        "
      >
        Stop
      </button>
      <button
        v-else
        type="button"
        class="btn primary"
        :disabled="status === 'picking' || !context.visible || context.busy"
        data-testid="sc-private-pick"
        @click="inspect"
      >
        {{ result ? 'Check another folder' : 'Check a folder' }}
      </button>
    </div>
    <div role="status">
      <p v-if="status === 'unavailable'">Could not complete the check. Try a local folder you can open.</p>
      <p v-else-if="status === 'stopped'">Check stopped.</p>
      <p v-else-if="status === 'checking'">Checking names…</p>
      <template v-else-if="result">
        <p>
          {{
            result.entries.length
              ? plural(result.entries.length, 'possible match', 'possible matches')
              : result.checked
                ? 'No matches in the names checked.'
                : 'No file names to check.'
          }}
          · {{ plural(result.checked, 'file name') }} checked
        </p>
        <p class="hint">
          {{ result.partial ? 'Partial list. Some files were outside this check. ' : '' }}A name alone cannot tell you what is
          inside.
        </p>
      </template>
    </div>
    <div v-if="result" class="care-actions">
      <button
        v-if="result.entries.length || result.other.length"
        type="button"
        class="btn"
        :aria-expanded="reveal"
        data-testid="sc-private-reveal"
        @click="
          category = result.entries.length ? '' : 'other';
          reveal = !reveal;
        "
      >
        <AppIcon name="lock" :size="16" />{{ reveal ? 'Hide names' : 'Show names' }}
      </button>
      <button type="button" class="btn quiet" @click="clear">Clear review</button>
    </div>
    <template v-if="result && reveal">
      <div class="care-actions" role="group" aria-label="Filter private file hints">
        <button v-if="result.entries.length" class="filter-chip" :aria-pressed="!category" type="button" @click="category = ''">
          All matches · {{ result.entries.length }}
        </button>
        <button
          v-for="group in groups"
          :key="group.label"
          class="filter-chip"
          type="button"
          :aria-pressed="category === group.label"
          @click="category = group.label"
        >
          {{ group.label }} · {{ group.total }}
        </button>
        <button
          v-if="result.other.length"
          type="button"
          class="filter-chip"
          data-testid="sc-private-other"
          :aria-pressed="category === 'other'"
          @click="category = 'other'"
        >
          Other PDFs and photos · {{ result.other.length }}
        </button>
      </div>
      <ul class="care-list">
        <li v-for="(row, i) in page" :key="i" class="match">
          <AppIcon :name="row.selection?.kind === 'Photo' ? 'image' : row.selection ? 'doc' : 'lock'" :size="18" />
          <div class="grow">
            <bdi>{{ row.name }}</bdi> · {{ row.category }}
            <p class="hint">{{ row.evidence }}</p>
          </div>
          <button
            v-if="row.selection"
            type="button"
            class="btn"
            data-testid="sc-private-options"
            :aria-pressed="selected === row"
            @click="selected = selected === row ? undefined : row"
          >
            {{ selected === row ? 'Close' : 'Review options' }}
          </button>
        </li>
      </ul>
      <div v-if="visible.length > pageSize" class="care-actions">
        <span>{{ offset + 1 }}–{{ offset + page.length }} of {{ visible.length }}</span>
        <button type="button" class="btn quiet" :disabled="!offset" @click="offset -= pageSize">Previous</button>
        <button type="button" class="btn" :disabled="offset + pageSize >= visible.length" @click="offset += pageSize">
          Next
        </button>
      </div>
      <div v-if="selected?.selection" class="care-note" role="status">
        <bdi>{{ selected.name }}</bdi> · {{ bytes(selected.selection.bytes) }}
        <p>Folder access has ended. Select the file again below. Confirm the location yourself in case two files match.</p>
      </div>
    </template>
  </section>
  <ShareInspection v-if="selected?.selection" :context="context" :selection="selected.selection" />
  <PdfTextReview
    v-if="status === 'idle' && selected?.selection?.kind !== 'Photo'"
    :context="context"
    :selection="selected?.selection"
  />
</template>
<style scoped>
.art {
  width: 58px;
  height: 58px;
}
.match {
  flex-wrap: wrap;
  gap: 10px;
}
.match .grow {
  flex-basis: 210px;
}
bdi {
  overflow-wrap: anywhere;
}
</style>
