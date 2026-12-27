<script setup lang="ts">
import { computed, inject, ref, watch } from 'vue';
import type { CareRow } from '@/bindings/CareRow';
import type { CareFolder } from '@/bindings/CareFolder';
import type { SystemCareContext } from '@/lib/system-care/contract';
import { bytes, exact, plural } from '@/lib/format';
import { folderControls } from '@/lib/system-care/review';
import { useCarePlan } from '@/lib/system-care/sharedPlan';
import { driveTiles } from '@/lib/system-care/storage/analytics';
import { asRow, blockIcon, grew, towardsGoal, volume } from '@/lib/system-care/storage/drive';
import CareIcon from '../CareIcon.vue';
import SpaceActions from './SpaceActions.vue';

const props = defineProps<{ active: boolean; context: SystemCareContext; tasks: ReadonlyArray<{ id: string; title: string }> }>();
const emit = defineEmits<{ task: [id: string]; choose: []; cleanup: [] }>();
const controls = inject(folderControls, null);
const plan = useCarePlan();
const drive = computed(() => controls?.drive ?? null);
const disk = computed(() => volume(drive.value));
const groups = computed(() => plan?.groups.value ?? []);
const amount = computed(() => plan?.amount.value ?? 0);
const goal = ref<number | null>(null);
const custom = ref(false);
const requested = ref<number>();
const target = computed(() => {
  const n = custom.value ? requested.value : goal.value;
  return n && Number.isFinite(n) && n > 0 && n <= 1_000_000 ? Math.round(n * 1e9) : 0;
});
const remaining = computed(() => Math.max(0, target.value - amount.value));
const fill = computed(() => towardsGoal(groups.value, target.value, amount.value));
type Action = 'tidy' | 'shrink' | 'move' | 'large';
const mode = ref<Action>();
const actions = [
  { id: 'shrink', label: 'Shrink instead of delete', icon: 'video' },
  { id: 'tidy', label: 'Tidy Downloads', icon: 'folder' },
  { id: 'move', label: 'Move to another drive or computer', icon: 'space' },
] as const;
const external = computed(() => drive.value?.externalDrive && props.tasks.some((t) => t.id === 'archive'));
const remainingTasks = computed(() => props.tasks.filter((t) => !external.value || t.id !== 'archive'));
const downloads = computed(() => drive.value?.rows.find((row) => row.name === 'Downloads'));
watch(
  () => props.context.guidedTask,
  (id) => {
    if (id === 'tidy' || id === 'shrink' || id === 'move') mode.value = id;
  },
  { immediate: true },
);
const section = ref('');
const selected = ref('');
const personal = ref(false);
const libraries = ref(false);
const prior = ref<CareFolder | null>(null);
const growth = computed(() => grew(prior.value, drive.value));
const showList = ref(false);
const last = computed(() =>
  controls?.mappedAt ? new Date(controls.mappedAt).toLocaleTimeString(undefined, { hour: 'numeric', minute: '2-digit' }) : '',
);
watch(drive, (_, previous) => {
  section.value = '';
  selected.value = '';
  if (controls?.personal === personal.value && !!controls?.libraries === libraries.value) prior.value = previous;
  else prior.value = null;
  personal.value = !!controls?.personal;
  libraries.value = !!controls?.libraries;
});
watch(
  () => props.context.visible,
  (shown) => {
    if (shown && controls && !controls.mapping && (!controls.mappedAt || Date.now() - controls.mappedAt > 60_000))
      void controls.mapDrive();
  },
  { immediate: true },
);
const part = computed(() => drive.value?.rows.find((x) => x.name === section.value));
const rows = computed(() => part.value?.breakdown?.map(asRow) ?? drive.value?.rows ?? []);
const tiles = computed(() => driveTiles(rows.value));
const outside = computed(() => rows.value.filter((row) => row.logical > 0).length - tiles.value.length);
const largest = computed(() =>
  (part.value ? [part.value] : (drive.value?.rows ?? []))
    .flatMap((row) => row.largest ?? [])
    .sort((a, b) => b.logical - a.logical)
    .slice(0, 12),
);
const title = computed(() => {
  if (mode.value) return 'Space Map';
  if (section.value) return section.value;
  const first = drive.value?.rows.find((row) => row.logical > 0);
  if (!first) return 'Space Map';
  return first.name + ' · ' + bytes(first.logical);
});
function open(row: CareRow | null) {
  if (row?.directory && row.breakdown?.length) {
    section.value = row.name;
    selected.value = '';
    showList.value = false;
  } else {
    selected.value = row?.name ?? '';
    showList.value = true;
  }
}
function selectGoal(value: number) {
  goal.value = goal.value === value && !custom.value ? null : value;
  custom.value = false;
}
function suggest() {
  const keys = fill.value;
  for (const key of keys) plan?.toggle(key);
}
function pickTask(id: string) {
  if (id === 'large' && !props.context.folder && controls) {
    mode.value = 'large';
    return;
  }
  emit('task', id);
}
const icons: Record<string, 'folder' | 'photo' | 'package' | 'speed' | 'space'> = {
  large: 'folder',
  copies: 'photo',
  archive: 'package',
  growth: 'speed',
  drive: 'space',
};
</script>
<template>
  <div class="drive-view" data-testid="sc-drive-map">
    <header>
      <div>
        <button
          v-if="part && !mode"
          class="link"
          @click="
            section = '';
            selected = '';
            showList = false;
          "
        >
          ‹ This computer
        </button>
        <h2>{{ title }}</h2>
        <p v-if="disk">{{ bytes(disk.free) }} free of {{ bytes(disk.capacity) }} · {{ last }}</p>
        <p v-else-if="!controls?.mapping">Drive capacity unavailable</p>
        <div v-if="disk" class="gauge" aria-hidden="true"><i :style="{ width: disk.percent + '%' }"></i></div>
      </div>
      <div class="goal" role="group" aria-label="Space goal">
        <span>I need</span>
        <button v-for="size in [10, 20, 50]" :key="size" :aria-pressed="!custom && goal === size" @click="selectGoal(size)">
          {{ size }} GB
        </button>
        <button :aria-pressed="custom" @click="custom = !custom">Other</button>
        <input
          v-if="custom"
          v-model="requested"
          type="number"
          aria-label="Custom goal in GB"
          placeholder="GB"
          min="0.01"
          max="1000000"
          step="0.01"
        />
      </div>
    </header>
    <div class="workbench" :class="{ short: target || amount }">
      <SpaceActions v-if="mode" :mode="mode" :context="context" :downloads="downloads" @close="mode = undefined" />
      <div v-else class="map" data-testid="sc-auto-blocks" role="group" aria-label="Measured file sizes">
        <button
          v-for="(tile, index) in tiles"
          :key="index"
          class="block"
          :class="{ small: tile.width < 21 || tile.height < 25, single: tiles.length === 1 }"
          :style="{ left: tile.x + '%', top: tile.y + '%', width: tile.width + '%', height: tile.height + '%' }"
          :aria-label="(tile.row?.name ?? 'Other measured items') + ', ' + bytes(tile.size)"
          :title="(tile.row?.name ?? 'Other measured items') + ' · ' + exact(tile.size)"
          :aria-pressed="!!selected && tile.row?.name === selected"
          @click="open(tile.row)"
        >
          <span>
            <CareIcon v-if="tile.height >= 20 && tile.width >= 14" :name="blockIcon(tile.row?.name ?? 'Other')" />
            <bdi>{{ tile.row?.name ?? 'Other' }}</bdi><small>{{ bytes(tile.size) }}</small>
          </span>
        </button>
        <div v-if="!tiles.length && disk && !controls?.mapping" class="waiting">
          <CareIcon name="space" />
          <strong>{{ bytes(disk.used) }} in use</strong>
          <span>{{ controls?.personal ? 'No file sizes available for this map.' : 'Personal folders are not included.' }}</span>
          <button v-if="controls && !controls.personal" class="primary-action" @click="controls.mapDrive(true)">
            Include Downloads, Desktop and Documents
          </button>
        </div>
        <div v-else-if="!tiles.length" class="waiting" role="status">
          <CareIcon name="space" />
          <span>{{
            controls?.mapping
              ? 'Measuring local files…'
              : drive
                ? 'No files measured in these locations.'
                : 'Drive map unavailable.'
          }}</span>
        </div>
      </div>
      <aside>
        <h3>Good places to start</h3>
        <button
          v-for="item in groups"
          :key="item.key"
          class="option"
          :aria-pressed="item.selected ? 'true' : item.picked ? 'mixed' : 'false'"
          @click="plan?.toggle(item.key)"
        >
          <CareIcon
            :name="
              item.kind === 'project'
                ? 'code'
                : item.kind === 'copies'
                  ? 'folder'
                  : item.kind === 'leftovers'
                    ? 'apps'
                    : item.kind === 'privacy'
                      ? 'privacy'
                      : 'clean'
            "
          />
          <span
            ><bdi>{{ item.name }}</bdi
            ><small>{{
              item.kind === 'project'
                ? 'Builds may take longer'
                : item.kind === 'copies'
                  ? 'A keeper stays in each group'
                  : item.kind === 'leftovers'
                    ? 'After app removal'
                    : item.kind === 'privacy'
                      ? 'Page cache only'
                      : item.safety === 'Rebuilds itself'
                        ? 'Rebuilds itself'
                        : 'May download again'
            }}</small></span
          >
          <strong>{{ bytes(item.bytes) }}</strong>
          <i aria-hidden="true">{{ item.selected ? '✓' : item.picked ? '−' : '' }}</i>
        </button>
        <button v-if="!groups.length" class="option" @click="emit('cleanup')">
          <CareIcon name="clean" /><span>Clean up<small>Review app caches</small></span>
        </button>
        <button v-if="growth[0]" class="option" @click="showList = true">
          <CareIcon name="speed" /><span
            >What grew<small>{{ growth[0].name }} · {{ bytes(growth[0].bytes) }} more</small></span
          >
        </button>
        <button v-if="external" class="option" data-testid="sc-task-archive" @click="pickTask('archive')">
          <CareIcon name="space" /><span>External drive detected<small>Compare with an archive</small></span>
        </button>
        <button
          v-for="action in actions"
          :key="action.id"
          class="option"
          :data-testid="'sc-space-action-' + action.id"
          :aria-pressed="mode === action.id"
          @click="mode = mode === action.id ? undefined : action.id"
        >
          <CareIcon :name="action.icon" /><span>{{ action.label }}</span>
        </button>
        <button
          v-for="item in remainingTasks"
          :key="item.id"
          class="option"
          :data-testid="'sc-task-' + item.id"
          :aria-label="item.title"
          @click="pickTask(item.id)"
        >
          <CareIcon :name="icons[item.id] ?? 'folder'" /><span>{{ item.title }}</span>
        </button>
      </aside>
    </div>
    <div v-if="target || amount" class="summary">
      <div role="status">
        <div class="sentence">
          <strong v-if="amount">{{ bytes(amount) }} selected.</strong>
          <span v-if="target">{{ remaining ? bytes(remaining) + ' to reach your goal.' : 'Selection reaches your goal.' }}</span>
          <small v-if="amount">Moving to Safety Net keeps the space in use.</small>
        </div>
        <progress v-if="target" aria-label="Selected size toward goal" :value="Math.min(target, amount)" :max="target"></progress>
      </div>
      <button v-if="fill.length" @click="suggest">Select caches for goal</button>
      <button v-if="amount" class="primary-action" data-testid="sc-space-review" @click="plan?.review()">Review</button>
    </div>
    <div class="foot">
      <span role="status">{{
        controls?.mapIssue ||
        (controls?.mapping
          ? 'Checking…'
          : drive?.truncated || drive?.skipped
            ? 'Partial map · some areas skipped'
            : 'Measured locations only')
      }}</span>
      <button v-if="controls?.mapping" @click="controls.stopMap()">Stop</button>
      <button v-else-if="controls" @click="controls.mapDrive()">Recheck</button>
      <button
        v-if="controls && (tiles.length || !disk || controls.personal)"
        :disabled="controls.mapping"
        @click="controls.mapDrive(!controls.personal, controls.personal ? false : controls.libraries)"
      >
        {{ controls.personal ? 'Exclude personal folders' : 'Include Downloads, Desktop and Documents' }}
      </button>
      <button v-if="active" data-testid="sc-choose-folder" :disabled="!context.visible || context.busy" @click="emit('choose')">
        {{ context.folder ? 'Change folder' : 'Another drive or folder' }}
      </button>
      <button @click="showList = !showList" :aria-expanded="showList">
        {{ showList ? 'Hide details' : outside ? outside + ' more in details' : 'Details' }}
      </button>
    </div>
    <div v-if="showList" class="detail">
      <h3>Where did my space go?</h3>
      <p>
        System data can include updates, snapshots and shared files. The drive reports total space in use. The map shows file
        sizes in checked locations. They can differ.
      </p>
      <p v-if="!controls?.personal">Downloads, Desktop and Documents · Not included</p>
      <button
        v-if="controls"
        type="button"
        class="link"
        data-testid="sc-drive-libraries"
        :disabled="controls.mapping"
        @click="controls.mapDrive(controls.personal, !controls.libraries)"
      >
        {{ controls.libraries ? 'Exclude' : 'Include' }} Pictures, Music, Movies, Videos and Projects
      </button>
      <p v-if="controls">
        Only local folders at home with these names. Largest file names appear here. This choice lasts for this tab.
      </p>
      <p v-if="drive?.skipped">{{ plural(drive.skipped, 'entry', 'entries') }} unavailable or protected</p>
      <p v-if="drive?.linked">{{ plural(drive.linked, 'repeated link') }} counted once</p>
      <p v-if="drive?.truncated">Check limit reached. Other files may use space.</p>
      <button v-for="row in rows" :key="row.name" class="item" :class="{ chosen: row.name === selected }" @click="open(row)">
        <CareIcon :name="blockIcon(row.name)" /><bdi>{{ row.name }}</bdi
        ><span>{{ plural(row.files, 'file') }}</span
        ><span>{{ row.skipped && !row.files ? 'Unknown' : exact(row.logical) }}</span>
      </button>
      <template v-if="largest.length">
        <h3>Largest files in included folders</h3>
        <div v-for="(item, index) in largest" :key="index" class="item">
          <CareIcon :name="blockIcon(item.name)" /><bdi>{{ item.name }}</bdi
          ><span>{{ bytes(item.logical) }}</span>
        </div>
      </template>
    </div>
  </div>
</template>
<style scoped>
.drive-view {
  display: flex;
  flex-direction: column;
  min-height: 0;
  gap: clamp(9px, 1.3cqw, 20px);
  color: white;
  min-width: 0;
  font: inherit;
  font-size: clamp(13px, 1.25cqw, 16px);
  text-align: left;
}
header,
.goal,
.foot,
.summary,
.sentence,
.item {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}
header {
  justify-content: space-between;
}
h2,
h3,
p {
  color: inherit;
  margin: 0;
}
h2 {
  font-size: clamp(23px, 3cqw, 46px);
  font-weight: 620;
  letter-spacing: -0.04em;
}
h3 {
  font-size: clamp(15px, 1.55cqw, 23px);
  font-weight: 590;
}
p,
small {
  font-size: clamp(13px, 1.12cqw, 16px);
  line-height: 1.35;
}
p {
  margin-top: 4px;
}
.gauge {
  width: 100%;
  height: 4px;
  background: #ffffff30;
  margin-top: 8px;
  border-radius: 12px;
  overflow: hidden;
}
.gauge i {
  display: block;
  height: 100%;
  background: #7dffc0;
}
button {
  color: inherit;
  font: inherit;
  font-weight: 510;
  line-height: 1.2;
  background: transparent;
  border: 1px solid transparent;
  cursor: pointer;
  padding: 7px 10px;
  border-radius: 12px;
  min-width: 0;
}
button:hover {
  background: #ffffff1a;
}
button:focus-visible,
input:focus-visible {
  outline: 3px solid #7dffc0;
  outline-offset: -3px;
}
button:disabled {
  opacity: 0.55;
  cursor: default;
}
button.link {
  padding: 0 6px 6px 0;
}
.goal,
.summary,
.detail,
aside,
.waiting {
  border-radius: 20px;
  border: 1px solid #ffffff3d;
  background: #021e32a6;
}
.goal {
  padding: 5px 7px 5px 14px;
  gap: 3px;
}
.goal button[aria-pressed='true'],
button.primary-action {
  background: white;
  color: #063a50;
  font-weight: 600;
}
.goal input {
  width: 82px;
  padding: 5px 7px;
  color: white;
  background: #071e2f;
  border: 1px solid #ffffffa3;
  border-radius: 8px;
  font: inherit;
}
.goal input::placeholder {
  color: white;
}
.workbench {
  display: grid;
  grid-template-columns: minmax(0, 1.83fr) minmax(245px, 1fr);
  gap: clamp(8px, 1.3cqw, 18px);
  flex: 1 0 230px;
  min-height: 230px;
  max-height: 830px;
  grid-template-rows: minmax(0, 1fr);
}
.map {
  position: relative;
  min-width: 0;
  margin: -4px;
}
.block {
  position: absolute;
  padding: 4px;
  border: 0;
  display: block;
  text-align: center;
}
.block:hover {
  background: transparent;
}
.block span {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 2px;
  box-sizing: border-box;
  width: 100%;
  height: 100%;
  padding: 6px;
  overflow: hidden;
  background: linear-gradient(135deg, #83cfe535, #0050716b), #ffffff14;
  box-shadow: inset 0 0 0 1px #ffffff47;
  border-radius: clamp(16px, 2cqw, 27px);
  text-shadow: 0 1px 5px #00344a;
  transition:
    box-shadow 0.16s,
    background-color 0.16s;
}
.block:hover span,
.block[aria-pressed='true'] span,
.block:focus-visible span {
  background-color: #ffffff30;
  box-shadow: inset 0 0 0 3px #7dffc0;
}
.block :deep(img) {
  flex: 0 1 auto;
  min-height: 0;
  width: min(78%, 156px);
  max-height: calc(100% - 44px);
  object-fit: contain;
  filter: drop-shadow(0 8px 8px #00233526);
}
bdi {
  display: block;
  max-width: 100%;
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
}
.block bdi {
  flex: none;
  font-size: clamp(13px, 1.55cqw, 22px);
  font-weight: 600;
}
.block.small bdi {
  font-size: 13px;
}
.waiting {
  position: absolute;
  inset: 4px;
  display: grid;
  place-items: center;
  align-content: center;
  gap: 14px;
}
.waiting :deep(img) {
  width: clamp(120px, 24cqw, 260px);
  max-height: 24vh;
  object-fit: contain;
}
aside {
  padding: clamp(8px, 1.1cqw, 16px);
  overflow: auto;
  overscroll-behavior: contain;
  color: white;
}
aside h3 {
  margin: 4px 5px 8px;
}
.option {
  display: flex;
  width: 100%;
  gap: clamp(6px, 0.8cqw, 13px);
  padding: clamp(5px, 0.6cqw, 10px);
  align-items: center;
  text-align: left;
}
.option :deep(img),
.item :deep(img) {
  width: clamp(32px, 3.8cqw, 58px);
  height: clamp(32px, 3.8cqw, 58px);
  object-fit: contain;
  flex: none;
}
.option span {
  flex: 1;
  min-width: 0;
  overflow-wrap: anywhere;
}
.option small {
  display: block;
  font-weight: 400;
}
.option strong {
  font-size: clamp(13px, 1.2cqw, 17px);
  font-weight: 590;
  white-space: nowrap;
}
.option i {
  display: grid;
  place-items: center;
  width: 19px;
  height: 19px;
  flex: none;
  border: 1.5px solid white;
  border-radius: 50%;
  font-style: normal;
}
.option[aria-pressed='true'] {
  background: #7dffc02b;
  border-color: #7dffc07a;
}
.option[aria-pressed='true'] i {
  background: #7dffc0;
  border-color: #7dffc0;
  color: #06332e;
}
.foot {
  font-size: 13px;
  gap: 3px 6px;
}
.foot span {
  margin-right: auto;
}
.foot button,
.summary button:not(.primary-action) {
  border-color: #ffffff50;
  padding: 7px 9px;
}
.summary {
  border-radius: 17px;
  padding: 10px 12px;
}
.summary > div {
  flex: 1;
  min-width: 140px;
}
.summary progress {
  height: 9px;
  display: block;
  width: 100%;
  margin-top: 5px;
  accent-color: #7dffc0;
}
.summary strong {
  font-weight: 600;
}
.summary button.primary-action {
  padding: 11px 20px;
}
.detail {
  padding: 16px;
}
.detail h3:not(:first-child) {
  margin-top: 14px;
}
.item {
  text-align: left;
  width: 100%;
  border-bottom: 1px solid #ffffff21;
  flex-wrap: nowrap;
}
.item bdi {
  flex: 1;
}
.item.chosen {
  color: #7dffc0;
}
@container (max-width:850px) {
  .drive-view {
    gap: 9px;
  }
  .workbench {
    grid-template-columns: minmax(0, 1.55fr) minmax(230px, 1fr);
    min-height: 230px;
  }
  .goal {
    padding: 3px 6px 3px 9px;
    gap: 0;
  }
  .goal button,
  .foot button {
    padding: 6px;
  }
  .option {
    padding: 4px;
  }
  .option i {
    width: 16px;
    height: 16px;
  }
  .summary {
    padding: 7px 9px;
  }
  .sentence {
    gap: 2px 6px;
  }
}
@container care (max-height:680px) {
  .workbench.short {
    flex-basis: 210px;
    min-height: 210px;
  }
  .waiting :deep(img) {
    max-height: 20cqh;
  }
}
.block small {
  max-width: 100%;
  text-overflow: ellipsis;
  white-space: nowrap;
  overflow: hidden;
}
.block.single :deep(img) {
  width: min(68%, 275px);
}
.waiting strong {
  font-size: clamp(21px, 2.1cqw, 35px);
}
.waiting {
  text-align: center;
  padding: 12px;
}
@container (max-width:570px) {
  .workbench {
    display: flex;
    flex-direction: column;
    height: auto;
    flex: none;
  }
  .map {
    height: 288px;
  }
  aside {
    max-height: 270px;
  }
}
[data-theme='contrast'] .drive-view .block span,
[data-theme='contrast'] .drive-view .summary,
[data-theme='contrast'] .drive-view .option,
[data-theme='contrast'] .drive-view aside {
  background: #011827;
  border: 1px solid white;
}
@media (forced-colors: active) {
  .block span,
  .option[aria-pressed='true'] {
    border: 2px solid ButtonText;
  }
}
</style>
