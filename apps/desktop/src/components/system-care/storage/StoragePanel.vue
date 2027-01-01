<script setup lang="ts">
import { computed, inject, nextTick, ref, watch } from 'vue';
import type { CareRow } from '@/bindings/CareRow';
import DriveMap from './DriveMap.vue';
import CareTasks from '../CareTasks.vue';
import FolderMap from './FolderMap.vue';
import ScanStatus from './ScanStatus.vue';
import { call } from '@/lib/bridge';
import { settings } from '@/lib/store';
import { recoveryTotal } from '@/lib/system-care/check';
import { folderControls } from '@/lib/system-care/review';
import GrowthChart from './GrowthChart.vue';
import SavedReadings from './SavedReadings.vue';
import ArchiveReview from './ArchiveReview.vue';
import DuplicateReview from './DuplicateReview.vue';
import AppIcon from '@/components/AppIcon.vue';
import { bytes, exact, plural } from '@/lib/format';
import type { SystemCareContext, SystemCareRequest } from '@/lib/system-care/contract';
import {
  comparisonPoint,
  incomplete,
  entries,
  fat32Limit,
  freeChange,
  growth,
  known,
  record,
  sizeChange,
  sizeLabel,
  windowsNameIssue,
  type Colour,
  type ComparisonPoint,
  type Filter,
  type Reading,
  type SortKey,
} from '@/lib/system-care/storage/model';

const props = defineProps<{ context: SystemCareContext }>();
const emit = defineEmits<{ request: [request: SystemCareRequest] }>();
const task = ref('');
let guided: string | undefined;
watch(
  [() => props.context.guidedTask, () => props.context.visible],
  ([id, shown]) => {
    // Coming back to the same task must not undo what the person opened since.
    if (!shown && !id) guided = undefined;
    if (!shown || id === guided) return;
    guided = id;
    if (id === 'hidden') task.value = '';
    if (id && ['large', 'copies', 'archive', 'growth', 'drive'].includes(id)) task.value = id;
  },
  { immediate: true },
);
const controls = inject(folderControls, null);
const colour = ref<Colour>('type');
const measuredAt = computed(() => props.context.snapshot?.observedAt ?? 0);
const downloads = computed(() => /^downloads$/i.test(props.context.folder?.name ?? ''));
const tasks = [
  { id: 'large', title: 'Find large files', hint: 'Explore the Space Map and open folders.', icon: 'folder' },
  { id: 'copies', title: 'Find copies & similar photos', hint: 'Compare files side by side.', icon: 'compare' },
  {
    id: 'archive',
    title: 'Compare with an archive',
    hint: 'Check a second folder for missing or changed entries.',
    icon: 'layers',
  },
  { id: 'growth', title: 'Track folder size', hint: 'See what changed between checks.', icon: 'history' },
  { id: 'drive', title: 'Check a destination', hint: 'Check file sizes and Windows names.', icon: 'checklist' },
] as const;
watch(
  () => props.context.folder?.grant,
  (grant) => {
    if (!grant && task.value !== 'drive') task.value = '';
    if (grant && !task.value && props.context.visible) task.value = 'large';
  },
);
watch(
  () => props.context.tabId,
  () => {
    task.value = '';
  },
);
const folder = computed(() => (props.context.folder ? props.context.snapshot?.folder : null));
const unknown = computed(() => !!folder.value && !folder.value.files && incomplete(folder.value));
const held = ref<number | null>();
const readingHeld = ref(false);
let readingId = 0;
watch(
  [folder, task, () => props.context.visible],
  () => {
    readingId++;
    held.value = undefined;
    readingHeld.value = false;
  },
  { flush: 'sync' },
);
async function readHeld() {
  if (!props.context.visible || props.context.busy || readingHeld.value) return;
  const id = ++readingId;
  readingHeld.value = true;
  try {
    const total = recoveryTotal(await call('careRecovery'));
    if (id === readingId) held.value = total;
  } catch {
    if (id === readingId) held.value = null;
  } finally {
    if (id === readingId) readingHeld.value = false;
  }
}
const query = ref(''),
  filter = ref<Filter>('all'),
  proposedName = ref('');
const sort = ref<SortKey>('logical'),
  ascending = ref(false);
const columns = [
  { key: 'name', label: 'Name' },
  { key: 'files', label: 'Files' },
  { key: 'logical', label: 'File size' },
  { key: 'allocated', label: 'Allocated' },
] as const;
const categories = ['Folders', 'Pictures', 'Media', 'Documents', 'Archives', 'Other files'] as const;
type Category = (typeof categories)[number];
const category = ref<Category | null>(null);
function group(entry: { name: string; directory: boolean }): Category {
  if (entry.directory) return 'Folders';
  if (/\.(png|jpe?g|gif|tiff?|bmp|webp|heic|avif|svg)$/i.test(entry.name)) return 'Pictures';
  if (/\.(mp[34]|mov|m4[av]|webm|mkv|avi|wav|flac|ogg)$/i.test(entry.name)) return 'Media';
  if (/\.(pdf|docx?|xlsx?|pptx?|txt|md|csv|odt|ods|rtf)$/i.test(entry.name)) return 'Documents';
  if (/\.(zip|7z|rar|tar|gz|xz|bz2)$/i.test(entry.name)) return 'Archives';
  return 'Other files';
}
const shares = computed(() => {
  const reading = folder.value;
  if (!reading || !known(reading.logical) || !reading.logical) return [];
  const totals = new Map<Category, number>();
  for (const entry of reading.rows) {
    const key = group(entry);
    totals.set(key, (totals.get(key) ?? 0) + entry.logical);
  }
  return categories.map((key, index) => ({ key, index, size: totals.get(key) ?? 0 })).filter((part) => part.size > 0);
});
function toggle(key: Category) {
  focused.value = undefined;
  minimum.value = 0;
  category.value = category.value === key ? null : key;
  filter.value = 'all';
  query.value = '';
}
const minimum = ref(0);
const focused = ref<CareRow>();
const table = ref<HTMLDivElement>();
async function focusRow(row: CareRow) {
  query.value = '';
  category.value = null;
  filter.value = 'all';
  minimum.value = 0;
  focused.value = row;
  await nextTick();
  table.value?.focus();
}
function resetFilters() {
  focused.value = undefined;
  minimum.value = 0;
  category.value = null;
  filter.value = 'all';
  query.value = '';
}
const rows = computed(() => {
  if (focused.value) return [focused.value];
  const items = entries(
    folder.value?.rows ?? [],
    query.value,
    filter.value,
    sort.value,
    ascending.value,
    measuredAt.value,
    downloads.value,
  );
  return items.filter((entry) => (!category.value || group(entry) === category.value) && entry.logical >= minimum.value);
});
const shownBytes = computed(() => rows.value.reduce((sum, row) => sum + row.logical, 0));
const area = computed(() => {
  const f = folder.value;
  return f && f.capacity && known(f.free) && f.capacity >= f.free ? { used: f.capacity - f.free, total: f.capacity } : null;
});
const mapTotal = computed(() =>
  !category.value && !query.value.trim() && !minimum.value && filter.value === 'all' && !focused.value
    ? (folder.value?.logical ?? 0)
    : shownBytes.value,
);
const tintedChanges = computed(() => {
  const values = comparison.value?.changes;
  return values ? new Map(values.map((row) => [row.name, row.bytes])) : null;
});

watch([() => props.context.revision, folder], () => {
  focused.value = undefined;
  category.value = null;
});
const tooLarge = computed(() => folder.value?.rows.filter((entry) => !entry.directory && fat32Limit(entry.logical)).length ?? 0);
const nameIssue = computed(() => windowsNameIssue(proposedName.value));
const history = ref<Reading[]>([]);
const change = computed(() => freeChange(history.value));
const baseline = ref<ComparisonPoint | null>(null);
const latest = computed(() => {
  const snapshot = props.context.snapshot;
  return folder.value && snapshot ? comparisonPoint(snapshot.observedAt, folder.value) : null;
});
const savedReading = computed(() => {
  const current = latest.value;
  const measured = folder.value;
  if (!current || !measured || !current.at) return null;
  return {
    at: current.at,
    logical: current.logical,
    free: measured.free,
    files: measured.files,
    recursive: !!props.context.recursive,
  };
});
const comparison = computed(() => growth(baseline.value, latest.value));
watch(tintedChanges, (changes) => {
  if (!changes && colour.value === 'growth') colour.value = 'type';
});

watch([() => props.context.folder?.grant, () => props.context.recursive, () => props.context.tabId], () => {
  resetFilters();
  colour.value = 'type';
  history.value = [];
  baseline.value = null;
  proposedName.value = '';
});

watch(
  () => props.context.snapshot,
  (snapshot) => {
    if (snapshot && folder.value) history.value = record(history.value, snapshot.observedAt, folder.value);
  },
  { immediate: true },
);

function order(key: SortKey) {
  ascending.value = sort.value === key ? !ascending.value : key === 'name';
  sort.value = key;
}
</script>

<template>
  <div class="care-panel" :class="{ 'mapped-area': !task }" data-testid="sc-storage-panel">
    <DriveMap
      v-show="!task"
      :active="!task"
      :context="context"
      :tasks="tasks"
      @task="task = $event"
      @choose="emit('request', { type: 'choose-folder' })"
      @navigate="(section, task) => emit('request', { type: 'navigate', section, task })"
      @cleanup="emit('request', { type: 'navigate', section: 'cleanup' })"
    />
    <CareTasks v-if="task" :guided-task="context.guidedTask" v-model="task" section="Storage" :items="tasks" />
    <div v-if="task" class="care-actions">
      <div class="grow row">
        <AppIcon name="folder" :size="18" />
        <bdi v-if="context.folder" class="clip">{{ context.folder.name }}</bdi>
        <span v-else class="hint">{{
          task === 'drive'
            ? 'Optional folder check'
            : task === 'copies'
              ? 'Select a local folder to compare its files.'
              : task === 'archive'
                ? 'Select the working folder to compare.'
                : task === 'growth'
                  ? 'Follow the same folder over time.'
                  : 'Check a local folder including its subfolders.'
        }}</span>
        <span v-if="unknown" class="hint">Size not known</span>
        <span v-else-if="folder" class="hint">{{ sizeLabel(folder.logical) }} · {{ plural(folder.files, 'file') }}</span>
      </div>
      <button
        type="button"
        class="btn"
        :class="{ primary: !context.folder && task !== 'drive' }"
        :disabled="!context.visible || context.busy"
        data-testid="sc-choose-folder"
        @click="emit('request', { type: 'choose-folder' })"
      >
        <AppIcon name="open" :size="17" />{{ context.folder ? 'Change folder' : 'Choose a folder' }}
      </button>
      <button
        v-if="context.folder"
        type="button"
        class="btn"
        :class="{ primary: task === 'growth' && baseline }"
        :disabled="!context.visible || context.busy"
        @click="emit('request', { type: 'refresh' })"
      >
        <AppIcon name="retry" :size="17" />Refresh reading
      </button>
    </div>
    <p v-if="!context.folder && context.snapshot?.scratchMissing" class="care-note">
      The chosen temporary folder is unavailable.
    </p>
    <ScanStatus
      v-if="context.folder"
      :busy="context.busy"
      :visible="context.visible"
      :task="task"
      @cancel="emit('request', { type: 'cancel' })"
      >{{ context.folder.name }}</ScanStatus
    >
    <p v-if="context.folder && !folder && !controls?.progress" class="muted">
      {{ context.busy ? 'Checking folder details…' : 'No current folder reading. Refresh to try again.' }}
    </p>
    <section v-if="folder" v-show="task === 'large'" class="care-card">
      <div class="care-actions">
        <AppIcon name="layers" :size="18" />
        <h3 class="grow">Space Map</h3>
        <span v-if="folder.truncated || folder.skipped" class="badge warn">Partial review</span>
        <strong class="num" :title="known(folder.free) ? exact(folder.free) : undefined"
          >{{ sizeLabel(folder.free) }} available</strong
        >
        <span v-if="!unknown" class="hint num" :title="known(folder.allocated) ? exact(folder.allocated) : undefined"
          >Allocated · {{ sizeLabel(folder.allocated) }}</span
        >
      </div>
      <div v-if="area" class="drive" :aria-label="bytes(area.used) + ' used and ' + sizeLabel(folder.free) + ' free'">
        <span>{{ bytes(area.used) }} used</span>
        <meter aria-label="Drive space used" :max="area.total" :value="area.used" min="0"></meter>
        <span>{{ bytes(area.total) }} total</span>
      </div>
      <div class="care-actions">
        <div class="care-actions grow palette" aria-label="Colour map by" role="group">
          <button
            v-for="mode in ['type', 'age', 'growth'] as const"
            :key="mode"
            class="btn quiet"
            type="button"
            :disabled="mode === 'growth' && !tintedChanges"
            :aria-pressed="colour === mode"
            @click="colour = mode"
          >
            {{ mode === 'type' ? 'File type' : mode === 'age' ? 'Age' : 'Growth' }}
          </button>
        </div>
        <span v-if="!unknown && rows.length" class="hint">{{ sizeLabel(shownBytes) }} in this list</span>
        <button
          v-if="held === undefined"
          type="button"
          class="btn quiet"
          data-testid="sc-held"
          :disabled="!context.visible || context.busy || readingHeld"
          @click="readHeld"
        >
          <AppIcon name="history" :size="16" />{{ readingHeld ? 'Checking…' : 'Check Recovery size' }}
        </button>
        <span v-else role="status" class="hint">{{
          held === null ? 'Recovery size unknown' : sizeLabel(held) + ' in Recovery'
        }}</span>
        <button
          type="button"
          class="btn quiet"
          :disabled="!context.visible || context.busy"
          @click="emit('request', { type: 'navigate', section: 'cleanup', task: 'recovery' })"
        >
          <AppIcon name="open" :size="16" /> Review Recovery
        </button>
      </div>
      <p v-if="held !== undefined" class="hint">Recovery may use a different drive. Moving files there frees no space.</p>
      <p v-if="colour === 'age'" class="hint">Based on last change. A folder date can miss changes to files inside.</p>
      <p v-else-if="colour === 'growth'" class="hint">
        Compared by name with your saved point in this tab. A rename can look like growth.
      </p>
      <FolderMap
        :rows="rows"
        :total="mapTotal"
        :colour="colour"
        :now="measuredAt"
        :changes="tintedChanges"
        :can-enter="!!controls && !context.busy && context.visible"
        @enter="controls?.enter($event)"
        @show="focusRow"
      />
      <template v-if="shares.length">
        <div class="segments" role="group" aria-label="Filter by share of measured file size">
          <button
            v-for="part in shares"
            :key="part.key"
            type="button"
            :class="'colour-' + part.index"
            :style="{ width: (part.size / folder.logical) * 100 + '%' }"
            :aria-label="'Filter by ' + part.key + ', ' + exact(part.size)"
            :aria-pressed="category === part.key"
            :title="part.key + ' · ' + exact(part.size)"
            @click="toggle(part.key)"
          ></button>
        </div>
        <div class="care-actions key">
          <button
            v-for="part in shares"
            :key="part.key"
            type="button"
            class="row num"
            :aria-pressed="category === part.key"
            @click="toggle(part.key)"
          >
            <i :class="'colour-' + part.index" />{{ part.key }} <strong>{{ sizeLabel(part.size) }}</strong>
          </button>
          <button v-if="category" type="button" class="btn quiet" @click="category = null">Show all types</button>
        </div>
      </template>
      <p v-if="folder.truncated || folder.skipped" class="hint">
        <span v-if="folder.scanLimited || (folder.truncated && !folder.omitted)">Review limit reached. </span>
        <span v-if="folder.omitted"
          >{{ plural(folder.omitted, 'smaller entry', 'smaller entries') }} counted outside the list.
        </span>
        <span v-if="folder.skipped">{{ plural(folder.skipped, 'entry', 'entries') }} protected or unreadable. </span>
        Totals cover only measured items.
      </p>
      <p v-if="!context.recursive && folder.directories" class="hint">
        Select Include subfolders above to measure their contents.
      </p>
      <div class="care-actions">
        <strong class="grow">Largest entries</strong>
        <button
          v-if="focused || minimum || category || query || filter !== 'all'"
          type="button"
          class="btn quiet"
          @click="resetFilters"
        >
          <AppIcon name="close" :size="16" />Clear filters
        </button>
        <span role="status" class="hint">{{ rows.length }} of {{ folder.rows.length }} shown</span>
      </div>
      <div v-if="folder.rows.length" class="care-actions">
        <input
          v-model="query"
          @input="focused = undefined"
          type="search"
          class="input grow"
          aria-label="Filter by name"
          placeholder="Filter by name"
          autocomplete="off"
        />
        <select v-model="filter" @change="focused = undefined" class="select" aria-label="Entry type">
          <option value="all">All entries</option>
          <option value="folders">Folders</option>
          <option value="files">Files</option>
          <option value="skipped">Skipped items</option>
          <option value="downloads">Downloads</option>
          <option value="installers">Old installers</option>
          <option value="old">Large and old</option>
          <option value="projects">Projects</option>
        </select>
        <select v-model.number="minimum" class="select" aria-label="Minimum file size" @change="focused = undefined">
          <option :value="0">All sizes</option>
          <option :value="10 * 1024 ** 2">10 MiB or more</option>
          <option :value="100 * 1024 ** 2">100 MiB or more</option>
          <option :value="1024 ** 3">1 GiB or more</option>
        </select>
      </div>
      <p v-if="filter === 'downloads'" class="hint">
        Choose your Downloads folder or open it from the list with subfolders included.
      </p>
      <p v-if="filter === 'installers'" class="hint">
        Installer types last changed at least 90 days ago. Check whether you need an offline copy.
      </p>
      <p v-if="filter === 'old'" class="hint">Files of 100 MiB or more last changed at least 180 days ago.</p>
      <p v-if="filter === 'projects'" class="hint">
        Include subfolders to find signs of projects. Keep source files and releases.
      </p>
      <div v-if="rows.length" ref="table" class="scroll entries" tabindex="0">
        <table class="num" aria-label="Largest top-level entries">
          <thead>
            <tr>
              <th
                v-for="column in columns"
                :key="column.key"
                scope="col"
                :aria-sort="sort === column.key ? (ascending ? 'ascending' : 'descending') : undefined"
              >
                <button type="button" @click="order(column.key)">
                  {{ column.label }}<span v-if="sort === column.key" aria-hidden="true">{{ ascending ? ' ↑' : ' ↓' }}</span>
                </button>
              </th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="(entry, index) in rows" :key="index">
              <th scope="row">
                <button
                  v-if="controls && entry.token"
                  type="button"
                  class="row drill"
                  :disabled="!context.visible || context.busy"
                  :aria-label="'Open folder ' + entry.name"
                  @click="controls.enter(entry.token)"
                >
                  <AppIcon name="folder" :size="16" /><bdi>{{ entry.name }}</bdi
                  ><AppIcon name="chevron" :size="14" />
                </button>
                <span v-else class="row">
                  <AppIcon :name="entry.directory ? 'folder' : 'page'" :size="16" />
                  <span class="sr">{{ entry.directory ? 'Folder' : 'File' }}</span>
                  <bdi>{{ entry.name }}</bdi>
                </span>
                <span v-if="entry.skipped" class="hint">{{ entry.skipped }} skipped</span>
              </th>
              <template v-if="entry.skipped && !entry.files">
                <td>—</td>
                <td>Size not known</td>
                <td>—</td>
              </template>
              <template v-else>
                <td>{{ entry.files.toLocaleString() }}</td>
                <td :title="known(entry.logical) ? exact(entry.logical) : undefined">
                  {{ sizeLabel(entry.logical) }}
                  <meter v-if="folder.logical" aria-hidden="true" min="0" :max="folder.logical" :value="entry.logical" />
                </td>
                <td :title="known(entry.allocated) ? exact(entry.allocated) : undefined">{{ sizeLabel(entry.allocated) }}</td>
              </template>
            </tr>
          </tbody>
        </table>
      </div>
      <p v-else class="muted">
        {{ folder.rows.length ? 'No entries match these filters.' : 'No entries available to display.' }}
      </p>
      <details>
        <summary>How sizes are measured</summary>
        <div class="stack hint">
          <p>
            Up to 100 top-level entries. File categories use extensions. Folders include their measured contents. Grey shows
            measured bytes outside the list. Allocation can include shared blocks.
          </p>
          <p v-if="folder.linked">{{ plural(folder.linked, 'repeated link') }} excluded from totals.</p>
          <p v-if="context.snapshot?.platform === 'windows'">
            Allocation is unavailable. Files without a reliable identity are skipped.
          </p>
          <p>
            Growth colours need a comparison point and a later check of the same folder and depth. Inner blocks show measured
            sizes inside a folder.
          </p>
          <p v-if="folder.samePool === true">This location shares space with the temporary workspace. Count it once.</p>
          <p v-else-if="folder.samePool === false">Temporary files use a separate storage pool.</p>
          <p v-else>This location may share space with the temporary workspace. Avoid adding the two readings.</p>
          <p>Neither size predicts what removing a file would free.</p>
        </div>
      </details>
    </section>
    <ArchiveReview v-if="task === 'archive'" :context="context" />
    <DuplicateReview
      v-if="(folder || settings.careFolderChoice === true) && task === 'copies'"
      :context="context"
      @request="emit('request', $event)"
    />

    <section v-if="folder" v-show="task === 'growth'" class="care-card" data-testid="sc-growth">
      <div class="care-actions">
        <AppIcon name="compare" :size="18" />
        <h3 class="grow">What changed?</h3>
        <button
          type="button"
          class="btn"
          :disabled="!latest || !context.visible || context.busy || baseline?.at === latest?.at"
          data-testid="sc-baseline"
          @click="baseline = latest"
        >
          <AppIcon name="bookmark" :size="16" />{{ baseline ? 'Use latest reading' : 'Save comparison point' }}
        </button>
        <button v-if="baseline" type="button" class="btn" @click="baseline = null">Forget comparison</button>
      </div>
      <GrowthChart v-if="history.length" :history="history" />
      <p v-if="!latest" class="hint">
        A partial review can miss entries. Choose a smaller folder or refresh to compare complete readings.
      </p>
      <p v-else-if="!baseline" class="hint">
        Keep this reading and top-level names in this tab. Refresh later to see which sizes changed. Changing the folder or depth
        clears the comparison.
      </p>
      <template v-if="baseline">
        <p class="hint">
          Comparison point saved at {{ new Date(baseline.at).toLocaleString() }} · {{ sizeLabel(baseline.logical) }} in files
        </p>
        <template v-if="comparison">
          <strong class="num" role="status">{{ sizeChange(comparison.total) }} in measured files</strong>
          <p v-if="!comparison.changes" class="hint">
            Only totals can be compared reliably. Linked files or unclear labels can shift sizes between names.
          </p>
          <template v-else-if="comparison.changes.length">
            <ul class="care-list">
              <li v-for="row in comparison.changes.slice(0, 10)" :key="row.name">
                <bdi class="grow">{{ row.name }}</bdi><span class="hint">{{ row.label }}</span>
                <strong class="num">{{ sizeChange(row.bytes) }}</strong>
              </li>
            </ul>
            <p class="hint">
              Largest changes by top-level name, up to 10. A rename can appear twice. A missing name does not prove a file was
              deleted.
            </p>
          </template>
          <p v-else class="hint">No changes in top-level names or sizes.</p>
        </template>
        <p v-else-if="latest" class="hint">Refresh later to compare with this reading.</p>
      </template>
    </section>

    <SavedReadings v-if="task === 'growth'" :current="savedReading" :enabled="context.visible && !context.busy" />
    <details v-if="history.length" v-show="task === 'growth'" class="care-card">
      <summary>
        <AppIcon name="history" :size="17" />Recent readings
        <span v-if="folder && change !== null" class="muted">
          ·
          {{
            change === 0 ? 'Same space available' : bytes(Math.abs(change)) + (change > 0 ? ' more available' : ' less available')
          }}
        </span>
      </summary>
      <ul class="care-list">
        <li v-for="(reading, index) in history" :key="index" class="care-actions num">
          <span class="grow">{{ new Date(reading.at).toLocaleString() }}</span>
          <span
            >{{ sizeLabel(reading.free) }} available · {{ sizeLabel(reading.logical) }} in files
            {{ reading.partial ? '(partial)' : '' }}</span
          >
        </li>
      </ul>
      <p class="hint">
        Last five checks of this selection. Other activity can change available space. Missing entries do not prove deletion.
      </p>
    </details>

    <section v-show="task === 'drive'" class="care-card">
      <div class="care-actions">
        <AppIcon name="checklist" :size="18" />
        <h3 class="grow">Destination checks</h3>
        <button
          type="button"
          class="btn"
          :disabled="!context.visible || context.busy"
          data-testid="sc-job-readiness"
          @click="emit('request', { type: 'navigate', section: 'maintenance' })"
        >
          <AppIcon name="batch" :size="16" />Check job readiness
        </button>
      </div>
      <p v-if="tooLarge" class="care-note">
        {{ plural(tooLarge, 'top-level file') }} over the FAT32 limit. Choose a destination that supports larger files.
      </p>
      <div class="checks">
        <details>
          <summary><AppIcon name="folder" :size="19" />Drive compatibility<AppIcon name="chevron" :size="16" /></summary>
          <p class="hint">
            A FAT32 drive cannot take a single file of 4 GiB or more, even with ample space. Drive format, write access and
            metadata support are unverified.
          </p>
        </details>
        <details>
          <summary><AppIcon name="doc" :size="19" />Windows filename<AppIcon name="chevron" :size="16" /></summary>
          <label class="field">
            <span class="label">Filename only</span>
            <input
              v-model="proposedName"
              type="text"
              class="input"
              autocomplete="off"
              spellcheck="false"
              :aria-invalid="!!nameIssue"
              maxlength="256"
            />
          </label>
          <p role="status" :class="nameIssue ? 'bad' : 'hint'">
            {{ nameIssue ?? 'Checks common Windows naming restrictions only. Existing names may conflict.' }}
          </p>
        </details>
        <details>
          <summary><AppIcon name="copy" :size="19" />Comparing copies<AppIcon name="chevron" :size="16" /></summary>
          <p class="hint">
            Names, dates and sizes cannot prove a match. Compare contents in Files and verify a separate recovery copy. When both
            sides changed since the last shared version, keep both edits even if one looks newer.
          </p>
        </details>
      </div>
    </section>
  </div>
</template>

<style scoped>
.mapped-area {
  height: 100%;
  grid-template-rows: minmax(0, 1fr);
}
.drive {
  display: grid;
  grid-template-columns: auto 1fr auto;
  align-items: center;
  gap: 12px;
  color: var(--muted);
  font-size: 12px;
}
.drive meter {
  width: 100%;
  margin: 0;
}
.palette {
  gap: 4px;
}
.palette [aria-pressed='true'] {
  background: var(--tint);
  color: var(--tint-ink);
}
.drill {
  text-align: left;
  color: var(--action);
  max-width: 100%;
  min-width: 0;
}
.drill bdi {
  min-width: 0;
}
.care-actions > svg {
  color: var(--action);
}
.checks {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(224px, 100%), 1fr));
  gap: 10px;
  align-items: start;
}
.checks:has(details[open]) {
  grid-template-columns: 1fr;
}
.checks details {
  background: var(--canvas);
  border-radius: var(--r);
}
.checks details[open] {
  padding: 0 12px 12px;
}
.checks details[open] summary {
  margin: 0 -12px;
}
.checks summary {
  display: flex;
  align-items: center;
  list-style: none;
  border-radius: var(--r);
  color: var(--ink);
  padding: 12px;
}
.checks summary::-webkit-details-marker {
  display: none;
}
.checks summary:hover {
  color: var(--action);
}
.checks summary svg:first-child {
  box-sizing: content-box;
  padding: 8px;
  margin-right: 10px;
  border-radius: var(--r);
  color: var(--action);
  background: var(--tint);
}
.checks summary svg:last-child {
  margin-left: auto;
  color: var(--muted);
}
.checks details[open] summary svg:last-child {
  transform: rotate(90deg);
}
.segments {
  display: flex;
  border-radius: var(--r);
  background: var(--line);
  overflow: hidden;
}
.segments button {
  height: 26px;
  box-shadow: inset -1px 0 var(--panel);
  transition: opacity var(--fast);
}
.segments button:focus-visible {
  outline-offset: -3px;
  outline-color: var(--ink);
}
.segments button:hover,
.segments button[aria-pressed='true'] {
  opacity: 0.72;
}
.colour-0 {
  background: var(--qh-forest);
}
.colour-1 {
  background: var(--qh-mint);
}
.colour-2 {
  background: var(--qh-amber);
}
.colour-3 {
  background: var(--qh-slate);
}
.colour-4 {
  background: color-mix(in srgb, var(--qh-forest), var(--qh-mint));
}
.colour-5 {
  background: var(--line-strong);
}
.key button.row {
  padding: 6px;
  border-radius: var(--r-s);
  font-size: 13px;
}
.key i {
  width: 10px;
  height: 10px;
  border-radius: 3px;
}
.key button:hover,
.key button[aria-pressed='true'] {
  background: var(--tint);
  color: var(--tint-ink);
}
.entries {
  max-height: min(45vh, 420px);
}
thead th {
  position: sticky;
  top: 0;
  background: var(--panel);
}

meter {
  display: block;
  width: min(100%, 8rem);
  margin-left: auto;
  height: 8px;
  accent-color: var(--action);
}
meter::-webkit-meter-bar {
  background: var(--line);
  border: 0;
}
meter::-webkit-meter-optimum-value {
  background: var(--action);
  border-radius: var(--r);
}

.select {
  width: auto;
}
input[type='search'] {
  flex-basis: 12rem;
}
summary {
  color: var(--action);
  cursor: pointer;
  font-weight: 550;
}
table {
  border-collapse: collapse;
  width: 100%;
  table-layout: fixed;
}
th,
td {
  border-bottom: 1px solid var(--line);
  padding: 8px 4px;
  overflow-wrap: anywhere;
  text-align: right;
  font-size: 13px;
}
th:first-child {
  text-align: left;
  width: 40%;
}
th button {
  font-weight: 500;
  min-height: 28px;
  text-align: inherit;
}
th button:hover {
  color: var(--action);
}
tbody th {
  font-weight: 500;
}
tbody tr:hover {
  background: var(--sunken);
}
tbody svg {
  flex-shrink: 0;
  color: var(--muted);
}
details > :not(summary) {
  margin-top: 10px;
}
</style>
