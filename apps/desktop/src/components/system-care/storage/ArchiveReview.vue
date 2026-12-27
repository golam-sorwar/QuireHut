<script setup lang="ts">
import { computed, ref, shallowRef, onBeforeUnmount, watch } from 'vue';
import type { CareFolder } from '@/bindings/CareFolder';
import AppIcon from '@/components/AppIcon.vue';
import { call } from '@/lib/bridge';
import { openSearched } from '@/lib/store';
import { plural } from '@/lib/format';
import { sizeLabel } from '@/lib/system-care/storage/model';
import { archiveLabels, compareListings, type ArchiveStatus } from '@/lib/system-care/storage/archive';
import type { SystemCareContext } from '@/lib/system-care/contract';

const props = defineProps<{ context: SystemCareContext }>();
const archive = shallowRef<{ name: string; data: CareFolder; at: number }>();
const pending = ref(false),
  message = ref('');
const filter = ref<ArchiveStatus>();
const work = computed(() => props.context.folder && props.context.snapshot?.folder);
const match = computed(() => (work.value && archive.value ? compareListings(work.value, archive.value.data) : null));
const rows = computed(() => match.value?.rows.filter((row) => !filter.value || row.status === filter.value) ?? []);
const enabled = computed(() => props.context.visible && !props.context.busy && !pending.value);
const sides = ['work', 'archive'] as const;
let version = 0;
let reading = '';
function clear() {
  version++;
  if (reading) void call('cancelSystemCare', { id: reading }).catch(() => {});
  reading = '';
  pending.value = false;
  archive.value = filter.value = undefined;
  message.value = '';
}
watch(
  [
    () => props.context.visible,
    () => props.context.tabId,
    () => props.context.revision,
    () => props.context.folder?.grant,
    () => props.context.recursive,
    work,
  ],
  clear,
  { flush: 'sync' },
);
onBeforeUnmount(clear);

async function choose() {
  if (!enabled.value || !work.value) return;
  clear();
  const current = version;
  pending.value = true;
  let grant = '';
  try {
    const chosen = await call('pickCareFolder');
    if (!chosen) return;
    grant = chosen.grant;
    if (version !== current) return;
    if (!grant || !chosen.folder) {
      message.value = 'Choose a local archive folder.';
      return;
    }
    reading = crypto.randomUUID();
    const next = await call('systemCare', { id: reading, grant, recursive: !!props.context.recursive });
    if (version !== current) return;
    if (next.folder) archive.value = { name: chosen.name, data: next.folder, at: next.observedAt };
    else message.value = 'Archive unavailable. Reconnect the drive or choose another folder.';
  } catch {
    if (version === current) message.value = 'Could not check the archive. Choose another local folder.';
  } finally {
    if (grant) void call('forgetCareFolder', { grant }).catch(() => {});
    if (current === version) {
      reading = '';
      pending.value = false;
    }
  }
}
</script>

<template>
  <section class="care-card" data-testid="sc-archive-review">
    <div class="care-actions">
      <AppIcon name="compare" :size="19" />
      <h3 class="grow">Working folder and archive</h3>
      <button v-if="archive || pending" class="btn quiet" type="button" @click="clear">
        {{ pending ? 'Stop check' : 'Clear archive' }}
      </button>
    </div>
    <div class="sides">
      <div>
        <AppIcon name="folder" :size="22" /><span>Working folder</span>
        <bdi>{{ context.folder?.name ?? 'Choose a folder above' }}</bdi>
        <span v-if="work" class="hint"
          >{{ sizeLabel(work.logical) }} · {{ plural(work.files, 'file') }} ·
          {{ new Date(context.snapshot!.observedAt).toLocaleTimeString() }}</span
        >
      </div>
      <div>
        <AppIcon name="layers" :size="22" /><span>Archive folder</span>
        <template v-if="archive">
          <bdi>{{ archive.name }}</bdi>
          <span class="hint"
            >{{ sizeLabel(archive.data.logical) }} · {{ plural(archive.data.files, 'file') }} ·
            {{ new Date(archive.at).toLocaleTimeString() }}</span
          >
        </template>
        <button
          class="btn"
          :class="{ primary: !archive }"
          type="button"
          :disabled="!enabled || !work"
          data-testid="sc-archive-folder"
          @click="choose"
        >
          {{ pending ? 'Checking…' : archive ? 'Check another archive' : 'Choose archive folder' }}
        </button>
      </div>
    </div>
    <p class="hint">
      Compare top-level names and sizes{{ context.recursive ? ' with subfolder totals' : ' without subfolders' }}. Choose two
      separate local folders. Nothing is copied or removed.
    </p>
    <p v-if="message" role="alert" class="care-note">{{ message }}</p>
    <p v-if="archive && !match" class="care-note" role="status">
      Partial readings, shared links or unclear names prevent a reliable comparison. Try smaller folders.
    </p>
    <template v-if="match">
      <div class="filters" role="group" aria-label="Filter by comparison">
        <button
          v-for="(label, key) in archiveLabels"
          :key="key"
          class="btn"
          type="button"
          :aria-pressed="filter === key"
          @click="filter = filter === key ? undefined : key"
        >
          <span class="num">{{ match.counts[key] }}</span>{{ label }}
        </button>
      </div>
      <p class="hint" role="status">
        {{ plural(rows.length, 'entry', 'entries') }} shown. Equal sizes can hide different contents. A renamed file can appear on
        both lists.
      </p>
      <div v-if="rows.length" class="scroll" tabindex="0">
        <table aria-label="Archive listing comparison">
          <thead>
            <tr>
              <th>Name</th>
              <th>Working</th>
              <th>Archive</th>
              <th>Observation</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="row in rows" :key="row.name">
              <th scope="row">
                <bdi>{{ row.name }}</bdi>
              </th>
              <td v-for="side in sides" :key="side" class="num">
                <template v-if="row[side]"
                  ><AppIcon :name="row[side].directory ? 'folder' : 'page'" :size="14" /> {{ sizeLabel(row[side].logical)
                  }}<small v-if="row[side].directory">{{ plural(row[side].files, 'file') }}</small></template
                >
                <span v-else class="hint">Unlisted</span>
              </td>
              <td>{{ archiveLabels[row.status] }}</td>
            </tr>
          </tbody>
        </table>
      </div>
    </template>
    <div class="care-actions">
      <p class="hint grow">
        For content checks, choose both folders in Files and enable Compare file contents. That check includes hidden files.
      </p>
      <button
        class="btn"
        type="button"
        :disabled="!enabled"
        data-testid="sc-open-folder-comparison"
        @click="openSearched('compare folders', 'files')"
      >
        <AppIcon name="open" :size="16" />Compare folders in Files
      </button>
    </div>
  </section>
</template>
<style scoped>
.sides,
.filters {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 10px;
}
.sides > div {
  display: grid;
  justify-items: start;
  gap: 6px;
  min-width: 0;
  background: var(--canvas);
  padding: 14px;
  border-radius: var(--r);
}
.sides bdi {
  font: 500 17px var(--display);
  overflow-wrap: anywhere;
  max-width: 100%;
}
.sides span,
.filters button {
  font-size: 13px;
}
.sides button,
.filters button {
  white-space: normal;
  text-align: left;
}
.filters {
  grid-template-columns: repeat(auto-fit, minmax(min(150px, 100%), 1fr));
}
.filters button {
  justify-content: flex-start;
  padding: 10px;
}
.filters button[aria-pressed='true'] {
  color: var(--tint-ink);
  background: var(--tint);
  border-color: var(--action);
}
.filters .num {
  font: 500 20px var(--display);
  color: var(--action);
}
.scroll {
  max-height: min(350px, 38vh);
}
table {
  width: 100%;
  border-collapse: collapse;
  table-layout: fixed;
  font-size: 13px;
}
th,
td {
  font-weight: 400;
  text-align: left;
  padding: 9px 5px;
  border-bottom: 1px solid var(--line);
  overflow-wrap: anywhere;
}
thead th {
  position: sticky;
  top: 0;
  background: var(--panel);
  color: var(--muted);
}
th:first-child {
  width: 34%;
}
small {
  display: block;
  color: var(--muted);
}
svg {
  color: var(--action);
  vertical-align: middle;
}
@container (max-width:520px) {
  .sides {
    grid-template-columns: 1fr;
  }
}
</style>
