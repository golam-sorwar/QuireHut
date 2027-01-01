<script setup lang="ts">
import { computed, ref, shallowRef, onBeforeUnmount, watch } from 'vue';
import type { CareArchiveComparison } from '@/bindings/CareArchiveComparison';
import type { CareArchiveStatus } from '@/bindings/CareArchiveStatus';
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
const checked = shallowRef<{ name: string; data: CareArchiveComparison; at: number }>();
const status = ref<CareArchiveStatus>();
const contentLabels: Record<CareArchiveStatus, string> = {
  same: 'Same content',
  different: 'Different content',
  working: 'Working list only',
  archive: 'Archive list only',
  linked: 'Same file via links',
  unchecked: 'Not verified',
};
const examples = computed(() => checked.value?.data.rows.filter((row) => !status.value || row.status === status.value) ?? []);
const shown = computed(() =>
  status.value
    ? (checked.value?.data[status.value] ?? 0)
    : Object.keys(contentLabels).reduce((n, key) => n + (checked.value?.data[key as CareArchiveStatus] ?? 0), 0),
);
const work = computed(() => props.context.folder && props.context.snapshot?.folder);
const match = computed(() => (work.value && archive.value ? compareListings(work.value, archive.value.data) : null));
const rows = computed(() => match.value?.rows.filter((row) => !filter.value || row.status === filter.value) ?? []);
const enabled = computed(() => props.context.visible && !props.context.busy && !pending.value);
const sides = ['work', 'archive'] as const;
const amounts = ['working', 'archive'] as const;
let version = 0;
let reading = '';
function clear() {
  version++;
  if (reading) void call('cancelSystemCare', { id: reading }).catch(() => {});
  reading = '';
  pending.value = false;
  archive.value = filter.value = undefined;
  checked.value = status.value = undefined;
  message.value = '';
}
watch(
  [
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

async function choose(contents: boolean) {
  const working = props.context.folder?.grant;
  if (!enabled.value || !work.value || !working) return;
  clear();
  const current = version;
  pending.value = true;
  let grant = '';
  try {
    const chosen = await call('pickCareFolder');
    if (!chosen) return;
    grant = chosen.grant;
    if (version !== current) return;
    // A check that runs goes on behind another tab. A new one never starts there.
    if (!props.context.visible) {
      message.value = 'The check did not start, because another tab was in front. Choose the folder again.';
      return;
    }
    if (!grant || !chosen.folder) {
      message.value = 'Choose a local archive folder.';
      return;
    }
    reading = crypto.randomUUID();
    if (contents) {
      const data = await call('careCompareArchive', {
        id: reading,
        grant: working,
        archive: grant,
        recursive: !!props.context.recursive,
      });
      if (version === current) checked.value = { name: chosen.name, data, at: Date.now() };
      return;
    }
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
      <button v-if="archive || checked || pending" class="btn quiet" type="button" @click="clear">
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
        <template v-else-if="checked">
          <bdi>{{ checked.name }}</bdi>
          <span class="hint">Contents checked at {{ new Date(checked.at).toLocaleTimeString() }}</span>
        </template>
        <button
          class="btn"
          :class="{ primary: !archive && !checked }"
          type="button"
          :disabled="!enabled || !work"
          data-testid="sc-archive-folder"
          @click="choose(false)"
        >
          {{ pending ? 'Checking…' : 'Choose for names and sizes' }}
        </button>
        <button class="btn" type="button" :disabled="!enabled || !work" data-testid="sc-archive-content" @click="choose(true)">
          <AppIcon name="compare" :size="16" />Choose to compare contents
        </button>
      </div>
    </div>
    <p class="hint">
      Choose a separate local folder. Content checks read eligible files in both folders{{
        context.recursive ? ' and their subfolders' : ''
      }}. Nothing is copied or removed.
    </p>
    <template v-if="checked">
      <div class="filters" role="group" aria-label="Filter by content result">
        <button
          v-for="(label, key) in contentLabels"
          :key="key"
          class="btn"
          type="button"
          :aria-pressed="status === key"
          @click="status = status === key ? undefined : key"
        >
          <span class="num">{{ checked.data[key] }}</span>{{ label }}
        </button>
      </div>
      <p v-if="checked.data.skipped || checked.data.limited" class="care-note" role="status">
        Partial check. {{ checked.data.skipped }} entries skipped. Hidden, empty, linked or oversized files may be left out.
      </p>
      <p class="hint" role="status">
        {{ examples.length }} of {{ plural(shown, 'entry', 'entries') }} shown. Different names appear separately. Matching
        contents do not prove a complete backup.
      </p>
      <div v-if="examples.length" class="scroll" tabindex="0">
        <table aria-label="Archive content comparison">
          <thead>
            <tr>
              <th>File</th>
              <th>Working</th>
              <th>Archive</th>
              <th>Observation</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="(row, index) in examples" :key="index">
              <th scope="row">
                <bdi>{{ row.name }}</bdi><small v-if="row.folder"
                  >In <bdi>{{ row.folder }}</bdi></small
                >
              </th>
              <td v-for="amount in amounts" :key="amount">{{ row[amount] === null ? 'Unlisted' : sizeLabel(row[amount]!) }}</td>
              <td>
                {{ contentLabels[row.status]
                }}<small v-if="row.other"
                  >Same content as <bdi>{{ row.other }}</bdi> in the archive</small
                >
              </td>
            </tr>
          </tbody>
        </table>
      </div>
    </template>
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
      <p class="hint grow">For hidden files or a larger comparison, choose both folders again in Files.</p>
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
