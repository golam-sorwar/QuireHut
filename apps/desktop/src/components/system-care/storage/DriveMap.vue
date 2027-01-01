<script setup lang="ts">
import { call } from '@/lib/bridge';
import { settings, savingSettings, saveSettings } from '@/lib/store';
import { hiddenAmount, places, towardHiddenGoal } from '@/lib/system-care/storage/hidden';
import HiddenSpace from './HiddenSpace.vue';
import { computed, inject, ref, watch } from 'vue';
import type { CareRow } from '@/bindings/CareRow';
import type { CareFolder } from '@/bindings/CareFolder';
import type { CareMapView } from '@/bindings/CareMapView';
import type { CareSnapshots } from '@/bindings/CareSnapshots';
import type { SystemCareContext } from '@/lib/system-care/contract';
import { bytes, exact, plural } from '@/lib/format';
import { folderControls } from '@/lib/system-care/review';
import { useCarePlan } from '@/lib/system-care/sharedPlan';
import { accountedTiles, driveTiles } from '@/lib/system-care/storage/analytics';
import {
  blockIcon,
  coverage,
  grew,
  mapAreas,
  smallerLabel,
  towardsGoal,
  unknownLabel,
  volume,
} from '@/lib/system-care/storage/drive';
import ModalDialog from '@/components/ModalDialog.vue';
import CareIcon from '../CareIcon.vue';
import NativeAppIcon from '../NativeAppIcon.vue';
import { appArtwork } from '@/lib/system-care/performance/accuracy';
import SpaceActions from './SpaceActions.vue';
import ManagedStorage from './ManagedStorage.vue';

const props = defineProps<{ active: boolean; context: SystemCareContext; tasks: ReadonlyArray<{ id: string; title: string }> }>();
const emit = defineEmits<{
  task: [id: string];
  choose: [];
  cleanup: [];
  navigate: [section: 'apps' | 'cleanup' | 'privacy', task: string];
}>();
const controls = inject(folderControls, null);
const plan = useCarePlan();
const drive = computed(() => controls?.drive ?? null);
const disk = computed(() => volume(drive.value));
const facts = computed(() => drive.value?.space);
const chart = computed(() => coverage(drive.value));
const groups = computed(() => plan?.groups.value.filter((g) => Number.isSafeInteger(g.bytes) && g.bytes > 0) ?? []);
const showUnknown = ref(false);
const toolsOpen = ref(false);
const selectedArea = ref('');
const showChoice = computed(
  () => settings.careFolderChoice == null && props.active && props.context.visible && !props.context.folder,
);
const hidden = computed(() => hiddenAmount(drive.value));
function reveal(area = '') {
  selectedArea.value = area;
  showUnknown.value = true;
}
function large() {
  showUnknown.value = false;
  mode.value = 'large';
}
function navigateSection(section: 'apps' | 'cleanup' | 'privacy', task: string) {
  emit('navigate', section, task);
}
const fileSelection = ref(0);
const warning = computed(() => {
  const d = disk.value;
  return !d ? '' : d.free < 5e9 ? 'Very low space' : d.free < Math.min(d.capacity * 0.1, 15e9) ? 'Low space' : '';
});
const trashIssue = ref('');
const browseView = ref<CareMapView | null>(null);
const browseBusy = ref(false);
const browseId = ref('');
const browseMessage = ref('');
const snapshots = ref<CareSnapshots | null>(null);
const snapshotBusy = ref(false);
const showSaveMapPrompt = computed(
  () =>
    settings.careFolderChoice === true && settings.careSaveMap == null && !!drive.value && props.active && props.context.visible,
);
async function openBrowse(token?: string) {
  if (!props.context.visible || browseBusy.value) return;
  browseBusy.value = true;
  browseMessage.value = '';
  asking.value = null;
  await readFolder(token, 'Could not open this folder. Check folder access and try again.');
  browseBusy.value = false;
}
/** Counting a large folder takes a while, so it can be stopped. The last list stays. */
async function readFolder(token: string | undefined, problem: string) {
  const id = crypto.randomUUID();
  browseId.value = id;
  try {
    const view = await call('careMapBrowse', { id, ...(token ? { token } : {}) });
    if (browseId.value === id) browseView.value = view;
  } catch {
    if (browseId.value === id) browseMessage.value = problem;
  } finally {
    if (browseId.value === id) browseId.value = '';
  }
}
function stopBrowse() {
  const id = browseId.value;
  if (!id) return;
  browseId.value = '';
  browseMessage.value = 'Stopped. Nothing changed.';
  void call('cancelSystemCare', { id }).catch(() => {});
}
function closeBrowse() {
  stopBrowse();
  browseView.value = null;
  browseMessage.value = '';
}
/** The person decides this, because the places in a damaged list are no longer known. */
async function renewList() {
  if (browseBusy.value) return;
  try {
    await call('careMapAct', { token: '', action: 'renew' });
  } catch {
    browseMessage.value = 'Could not start a new list. Check folder permissions.';
    return;
  }
  await openBrowse(browseView.value?.trail.at(-1)?.token);
}
type MapEntry = CareMapView['entries'][number];
type MapAction = 'show' | 'leave' | 'offer' | 'trash';
const binName = computed(() => (props.context.snapshot?.platform === 'windows' ? 'Recycle Bin' : 'Trash'));
/** What waits for a clear yes: one item for the Trash, or older snapshots. */
const asking = ref<MapEntry | 'snapshots' | null>(null);
async function actOnMapEntry(entry: MapEntry, action: MapAction) {
  if (!props.context.visible || browseBusy.value) return;
  asking.value = null;
  browseBusy.value = true;
  browseMessage.value = '';
  try {
    await call('careMapAct', { token: entry.token, action });
    if (action === 'leave') {
      entry.left = true;
      entry.canTrash = false;
    } else if (action !== 'show') {
      const done =
        action === 'trash'
          ? `Moved ${entry.name} to ${binName.value}. Space comes back when you empty ${binName.value}.`
          : `${entry.name} is offered again.`;
      browseMessage.value = done;
      // The change is made. A list that can't be read again does not undo it.
      await readFolder(browseView.value?.trail.at(-1)?.token, `${done} The list could not be read again.`);
    }
  } catch {
    browseMessage.value = {
      trash: `${entry.name} stays in place. It may have changed, be open, or hold a photo library or cloud folder.`,
      show: `Could not show ${entry.name}. It may have moved.`,
      leave: 'Could not save this choice. Try again.',
      offer: 'Could not save this choice. Try again.',
    }[action];
  } finally {
    browseBusy.value = false;
  }
}
async function loadSnapshots(thinBytes?: number) {
  asking.value = null;
  if (!props.context.visible || snapshotBusy.value) return;
  snapshotBusy.value = true;
  try {
    snapshots.value = await call('careSnapshots', thinBytes ? { thinBytes } : {});
  } catch {
    snapshots.value = {
      supported: props.context.snapshot?.platform === 'macos',
      snapshots: [],
      message: 'Could not read local Time Machine snapshots.',
    };
  } finally {
    snapshotBusy.value = false;
  }
}
async function openTrash() {
  if (!props.context.visible || props.context.busy) return;
  try {
    await call('careOpenTrash');
  } catch {
    trashIssue.value = 'Could not open Trash.';
  }
}
const amount = computed(() => plan?.amount.value ?? 0);
const goal = ref<number | null>(null);
const custom = ref(false);
const requested = ref<number>();
const target = computed(() => {
  const n = custom.value ? requested.value : goal.value;
  return n && Number.isFinite(n) && n > 0 && n <= 1_000_000 ? Math.round(n * 1e9) : 0;
});
const potential = computed(() => amount.value + fileSelection.value);
const remaining = computed(() => Math.max(0, target.value - potential.value));
const suggestion = computed(() =>
  towardHiddenGoal(places(drive.value, groups.value, props.context.snapshot?.platform ?? ''), remaining.value).find(
    (r) => r.answer !== 'safe',
  ),
);
const fill = computed(() => towardsGoal(groups.value, target.value, amount.value));
type Action = 'tidy' | 'shrink' | 'move' | 'large';
const mode = ref<Action>();
watch(mode, () => {
  fileSelection.value = 0;
  showUnknown.value = false;
});
const actions = [
  { id: 'shrink', label: 'Shrink instead of delete', icon: 'video' },
  { id: 'tidy', label: 'Tidy Downloads', icon: 'folder' },
  { id: 'move', label: 'Move to another drive or computer', icon: 'space' },
] as const;
const external = computed(() => drive.value?.externalDrive && props.tasks.some((t) => t.id === 'archive'));
const remainingTasks = computed(() => props.tasks.filter((t) => !external.value || t.id !== 'archive'));
const downloads = computed(() => drive.value?.rows.find((row) => row.name === 'Downloads'));
let guided: string | undefined;
watch(
  [() => props.context.guidedTask, () => props.context.visible],
  ([id, shown]) => {
    // Coming back to the same task, or to none, must not undo what the person opened since.
    if (!shown && !id) guided = undefined;
    if (!shown || id === guided) return;
    guided = id;
    if (id === 'hidden') {
      mode.value = undefined;
      reveal();
    } else if (!id) showUnknown.value = false;
    if (id === 'tidy' || id === 'shrink' || id === 'move') mode.value = id;
  },
  { immediate: true },
);
const section = ref('');
const selected = ref('');
const iconsForApps = computed(() => appArtwork(props.context.checkedApps));
function artwork(row: CareRow | null) {
  if (!row || (section.value !== 'Apps' && section.value !== 'App data')) return '';
  return iconsForApps.value(row.name.replace(/\.app$/i, ''));
}
const personal = ref(false);
const libraries = ref(false);
const prior = ref<CareFolder | null>(null);
const growth = computed(() => grew(prior.value, drive.value));
const showList = ref(false);
const last = computed(() => {
  if (!controls?.mappedAt) return '';
  const when = new Date(controls.mappedAt);
  return controls.fromSaved
    ? 'Saved map from ' + when.toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' })
    : when.toLocaleTimeString(undefined, { hour: 'numeric', minute: '2-digit' });
});
watch(drive, (_, previous) => {
  fileSelection.value = 0;
  if (previous?.space?.continuing && facts.value && !facts.value.continuing) return;
  if (!props.context.visible && !drive.value) showUnknown.value = false;
  // A newer reading of the same places keeps the area that is open.
  const open = drive.value?.rows.find((row) => row.name === section.value);
  if (!open) section.value = '';
  if (!(open?.breakdown ?? drive.value?.rows)?.some((row) => row.name === selected.value)) selected.value = '';
  if (drive.value && controls?.personal === personal.value && !!controls?.libraries === libraries.value) prior.value = previous;
  else prior.value = null;
  personal.value = !!controls?.personal;
  libraries.value = !!controls?.libraries;
});
watch(
  [
    () => props.context.visible,
    () => props.active,
    () => settings.careFolderChoice,
    () => settings.careProtectedChoice,
    savingSettings,
  ],
  ([shown, active]) => {
    if (
      shown &&
      active &&
      !savingSettings.value &&
      controls &&
      !controls.mapping &&
      !controls.queued &&
      (!controls.mappedAt || Date.now() - controls.mappedAt > 60_000)
    )
      void controls.mapDrive();
  },
  { immediate: true },
);
const part = computed(() => drive.value?.rows.find((x) => x.name === section.value));
const rows = computed(() => mapAreas(drive.value, part.value));
const tiles = computed(() => (facts.value ? accountedTiles(rows.value) : driveTiles(rows.value)));
const outside = computed(() => Math.max(0, rows.value.filter((row) => row.logical > 0).length - tiles.value.length));
const largest = computed(() =>
  (part.value ? [part.value] : (drive.value?.rows ?? []))
    .flatMap((row) => row.largest ?? [])
    .sort((a, b) => b.logical - a.logical)
    .slice(0, 12),
);
const title = computed(() => {
  if (mode.value) return 'Space Map';
  if (section.value) return section.value;
  if (showUnknown.value) return unknownLabel;
  const c = chart.value;
  if (c && !c.enough)
    return (
      (controls?.mapping ? 'Still measuring · ' : '') +
      bytes(c.identified) +
      ' of ' +
      bytes(c.used) +
      (controls?.mapping ? '' : ' identified')
    );
  if (facts.value && !c) return 'Measured locations';
  const first = rows.value.find((row) => row.logical > 0 && row.name !== unknownLabel);
  if (!first) return 'Space Map';
  return first.name + ' · ' + (first.skipped ? 'At least ' : '') + bytes(first.logical);
});
function open(row: CareRow | null) {
  if (chart.value && !part.value && row?.name === unknownLabel) {
    reveal('unknown');
    return;
  }
  if (row?.name === smallerLabel) {
    showList.value = true;
    selected.value = '';
    return;
  }
  if (row && facts.value?.hidden && (part.value || !row.breakdown?.length)) {
    reveal(part.value?.name ?? row.name);
    return;
  }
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
    <section v-if="showChoice" class="scope-prompt" data-testid="sc-folder-prompt">
      <CareIcon name="space" />
      <div>
        <h2>See your whole drive</h2>
        <p>
          To explain hidden space, Computer Care checks names and sizes in your home folder and looks for apps on connected
          drives.
        </p>
        <p>It does not read file contents. It changes nothing without you.</p>
        <div class="scope-buttons">
          <button
            type="button"
            class="primary-action"
            data-testid="sc-allow-folders"
            :disabled="!!savingSettings"
            @click="saveSettings({ careFolderChoice: true })"
          >
            Look at my folders
          </button>
          <button
            type="button"
            data-testid="sc-decline-folders"
            :disabled="!!savingSettings"
            @click="saveSettings({ careFolderChoice: false })"
          >
            Not now
          </button>
        </div>
      </div>
    </section>
    <HiddenSpace
      v-else-if="showUnknown"
      :drive="drive"
      :context="context"
      :loading="!!controls?.mapping"
      :initial="selectedArea"
      :remaining="remaining"
      @navigate="navigateSection"
      @back="showUnknown = false"
      @large="large"
    />
    <template v-else>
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
          <button
            v-if="!mode && (hidden || chart?.unknown || part)"
            type="button"
            class="link hidden-link"
            data-testid="sc-hidden-open"
            @click="reveal(section)"
          >
            {{ part ? 'Help me decide' : hidden ? bytes(hidden) + ' in hidden places · See what it is' : 'Explain hidden space' }}
            ›
          </button>
          <p v-if="disk">
            {{ bytes(disk.free) }} free of {{ bytes(disk.capacity) }} · {{ last }} <span v-if="warning">· {{ warning }}</span>
          </p>
          <p v-else-if="!controls?.mapping">Drive capacity unavailable</p>
          <p v-if="facts?.additional != null">macOS may make {{ bytes(facts.additional) }} more available</p>
          <div v-if="showSaveMapPrompt" class="save-map-banner" data-testid="sc-save-map-prompt">
            <span>Save this map privately so Space opens in under a second next time? Deleted if folder access turns off.</span>
            <button type="button" data-testid="sc-save-map-yes" @click="saveSettings({ careSaveMap: true })">Remember map</button>
            <button type="button" data-testid="sc-save-map-no" @click="saveSettings({ careSaveMap: false })">Not now</button>
          </div>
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
      <div class="workbench" :class="{ short: target || potential }">
        <SpaceActions
          v-if="mode"
          :mode="mode"
          :context="context"
          :downloads="downloads"
          @selected="fileSelection = $event"
          @close="mode = undefined"
        />
        <div
          v-else
          class="map"
          data-testid="sc-auto-blocks"
          role="group"
          :aria-label="facts ? 'Space used on disk' : 'Measured file sizes'"
        >
          <button
            v-for="(tile, index) in tiles"
            :key="index"
            class="block"
            :data-testid="!part && tile.row?.name === unknownLabel ? 'sc-unidentified' : undefined"
            :class="{ single: tiles.length === 1 }"
            :style="{
              left: tile.x + '%',
              top: tile.y + '%',
              right: 100 - tile.x - tile.width + '%',
              bottom: 100 - tile.y - tile.height + '%',
            }"
            :aria-label="(tile.row?.name ?? 'Other measured items') + ', ' + bytes(tile.size)"
            :title="(tile.row?.name ?? 'Other measured items') + ' · ' + exact(tile.size)"
            :aria-pressed="!!selected && tile.row?.name === selected"
            @click="open(tile.row)"
          >
            <span>
              <NativeAppIcon v-if="tile.row && artwork(tile.row)" :token="artwork(tile.row)" :name="tile.row.name" :size="48" />
              <CareIcon v-else :name="blockIcon(tile.row?.name ?? 'Other')" />
              <bdi>{{ tile.row?.name ?? 'Other' }}</bdi><small
                >{{ tile.row?.skipped ? 'At least ' : '' }}{{ bytes(tile.size) }}</small
              >
            </span>
          </button>
          <div v-if="!tiles.length && disk && !controls?.mapping" class="waiting">
            <CareIcon name="space" />
            <strong>{{ bytes(disk.used) }} in use</strong>
            <span>{{ controls?.personal ? 'No file sizes available for this map.' : 'Personal folders are not included.' }}</span>
            <button v-if="controls && settings.careFolderChoice === false" @click="reveal('unknown')">
              Check what is missing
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
          <h3 v-if="groups.length || growth.length">Good places to start</h3>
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
          <button v-if="growth[0]" class="option" @click="showList = true">
            <CareIcon name="speed" /><span
              >What grew<small>{{ growth[0].name }} · {{ bytes(growth[0].bytes) }} more</small></span
            >
          </button>
          <template v-if="facts?.volumes?.length">
            <h3>Other drives</h3>
            <button v-for="(v, i) in facts.volumes" :key="i" class="option" @click="emit('choose')">
              <CareIcon name="space" /><span
                ><bdi>{{ v.name }}</bdi
                ><small>{{ bytes(v.free) }} free of {{ bytes(v.capacity) }} · Choose a folder</small></span
              >
            </button>
          </template>
          <button v-if="remaining && suggestion" class="option" @click="reveal('goal')">
            <CareIcon :name="suggestion.icon" /><span>{{ suggestion.name }}<small>Consider for your goal</small></span
            ><strong>{{ bytes(suggestion.allocated) }}</strong>
          </button>
          <button
            type="button"
            class="tool-trigger"
            data-testid="sc-space-tools"
            :aria-expanded="toolsOpen"
            @click="toolsOpen = !toolsOpen"
          >
            <CareIcon name="apps" />All tools <span>{{ toolsOpen ? '−' : '+' }}</span>
          </button>
          <div v-if="toolsOpen" class="tools">
            <button v-if="!groups.length" class="option" @click="emit('cleanup')">
              <CareIcon name="clean" /><span>Clean up</span>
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
          </div>
        </aside>
      </div>
      <div v-if="target || potential" class="summary">
        <div role="status">
          <div class="sentence">
            <strong v-if="amount">{{ bytes(amount) }} selected.</strong>
            <small v-if="fileSelection">{{ bytes(fileSelection) }} in your file shortlist. No space freed yet.</small>
            <span v-if="target">{{
              remaining ? bytes(remaining) + ' to reach your goal.' : 'Selected sizes reach your goal.'
            }}</span>
            <small v-if="amount">Moving to Recovery keeps the space in use.</small>
          </div>
          <progress
            v-if="target"
            aria-label="Selected size toward goal"
            :value="Math.min(target, potential)"
            :max="target"
          ></progress>
        </div>
        <button v-if="fill.length" @click="suggest">Select caches for goal</button>
        <button v-if="amount" class="primary-action" data-testid="sc-space-review" @click="plan?.review()">Review</button>
      </div>
      <div class="foot">
        <span role="status">{{
          controls?.mapIssue ||
          (controls?.mapping
            ? 'Still measuring…'
            : drive?.truncated || drive?.skipped
              ? 'Partial map · some areas skipped'
              : 'Measured locations only')
        }}</span>
        <button v-if="section === 'Trash'" @click="openTrash">Open Trash</button>
        <button
          v-if="settings.careFolderChoice === true"
          type="button"
          data-testid="sc-browse-folders"
          :disabled="browseBusy"
          @click="browseView ? closeBrowse() : openBrowse()"
        >
          {{ browseView ? 'Close folder browser' : 'Browse folders' }}
        </button>
        <button
          v-if="context.snapshot?.platform === 'macos'"
          type="button"
          data-testid="sc-mac-snapshots"
          :disabled="snapshotBusy"
          @click="loadSnapshots()"
        >
          Local snapshots
        </button>
        <span v-if="trashIssue">{{ trashIssue }}</span>
        <button v-if="controls && (controls.mapping || controls.queued)" @click="controls.stopMap()">Stop</button>
        <button v-else-if="controls" @click="controls.mapDrive()">Recheck</button>
        <button v-if="active" data-testid="sc-choose-folder" :disabled="!context.visible || context.busy" @click="emit('choose')">
          {{ context.folder ? 'Change folder' : 'Another drive or folder' }}
        </button>
        <button @click="showList = !showList" :aria-expanded="showList">
          {{ showList ? 'Hide details' : outside ? outside + ' more in details' : 'Details' }}
        </button>
      </div>
      <p v-if="browseId || browseMessage" class="foot" data-testid="sc-browse-status">
        <span role="status">{{ browseId ? 'Counting this folder…' : browseMessage }}</span>
        <button v-if="browseId" type="button" data-testid="sc-browse-stop" @click="stopBrowse">Stop</button>
      </p>
      <div v-if="browseView" class="detail" data-testid="sc-map-browser">
        <div class="foot">
          <nav aria-label="Folder trail" class="goal">
            <button
              v-for="(crumb, idx) in browseView.trail"
              :key="crumb.token"
              type="button"
              :disabled="browseBusy"
              @click="openBrowse(crumb.token)"
            >
              {{ idx > 0 ? '› ' : '' }}{{ crumb.name }}
            </button>
          </nav>
          <span class="hint"
            >{{ browseView.truncated || browseView.skipped ? 'At least ' : '' }}{{ bytes(browseView.totalBytes) }}</span
          >
          <button type="button" @click="closeBrowse">Close</button>
        </div>
        <p v-if="browseView.unread" role="alert">
          The list of places you always leave can’t be read, so nothing can move from here.
          <button type="button" data-testid="sc-left-renew" :disabled="browseBusy" @click="renewList">Start a new list</button>
        </p>
        <p v-if="browseView.truncated" class="hint">This folder is too large to count completely. Open a folder inside it.</p>
        <p v-else-if="browseView.skipped" class="hint">
          {{ plural(browseView.skipped, 'item') }} could not be read or stayed out, such as links and cloud files.
        </p>
        <div v-for="entry in browseView.entries" :key="entry.token" class="item">
          <button v-if="entry.directory" type="button" class="link" :disabled="browseBusy" @click="openBrowse(entry.token)">
            {{ entry.name }} ›
          </button>
          <bdi v-else>{{ entry.name }}</bdi>
          <span>{{ bytes(entry.logical) }}</span>
          <button
            type="button"
            :disabled="browseBusy"
            :aria-label="'Show ' + entry.name + ' in folder'"
            @click="actOnMapEntry(entry, 'show')"
          >
            Show in folder
          </button>
          <button
            v-if="entry.left || entry.canTrash"
            type="button"
            :disabled="browseBusy"
            :aria-label="(entry.left ? 'Offer ' : 'Always leave ') + entry.name + (entry.left ? ' again' : '')"
            data-testid="sc-map-leave"
            @click="actOnMapEntry(entry, entry.left ? 'offer' : 'leave')"
          >
            {{ entry.left ? 'Offer again' : 'Always leave' }}
          </button>
          <button
            v-if="entry.canTrash"
            type="button"
            :disabled="browseBusy"
            :aria-label="'Move ' + entry.name + ' to ' + binName"
            data-testid="sc-map-trash"
            @click="asking = entry"
          >
            Move to {{ binName }}
          </button>
        </div>
        <p v-if="browseView.more" class="hint">{{ plural(browseView.more, 'smaller item') }} not shown.</p>
      </div>
      <div v-if="snapshots" class="detail" data-testid="sc-snapshots-panel">
        <h3>Local Time Machine snapshots</h3>
        <p>{{ snapshots.message }}</p>
        <ul v-if="snapshots.snapshots.length">
          <li v-for="snap in snapshots.snapshots" :key="snap">{{ snap }}</li>
        </ul>
        <div class="foot">
          <button
            v-if="snapshots.supported && snapshots.snapshots.length"
            type="button"
            :disabled="snapshotBusy"
            @click="asking = 'snapshots'"
          >
            Ask macOS to thin snapshots
          </button>
          <button type="button" @click="call('careStorageSettings')">Open Storage settings</button>
          <button type="button" @click="snapshots = null">Close</button>
        </div>
      </div>
      <div v-if="showList" class="detail">
        <h3>Where did my space go?</h3>
        <ManagedStorage
          :platform="context.snapshot?.platform"
          :rows="drive?.rows ?? []"
          :enabled="context.visible && !context.busy"
        />
        <p v-if="context.snapshot?.platform === 'macos' && facts?.additional == null">
          macOS did not report how much extra space could become available.
        </p>
        <p>
          Drive usage includes reserved space and snapshots. Files are measured by their on-disk allocation. Hard links count
          once. Shared blocks may overlap.
        </p>
        <p v-if="settings.careFolderChoice === false">Personal folders are off. Change this in Always leave.</p>
        <p v-if="chart">
          Measured files use {{ exact(chart.identified) }} of {{ exact(chart.used) }}. Small blocks are enlarged for readability.
        </p>
        <p v-if="facts?.reasons.length">Not checked · {{ facts.reasons.join(', ') }}</p>
        <p v-if="facts?.cloud">{{ plural(facts.cloud, 'cloud entry', 'cloud entries') }} skipped</p>
        <p v-if="facts?.volumes.length">To eject, finish transfers and use your system’s Eject control.</p>

        <p v-if="drive?.skipped">{{ plural(drive.skipped, 'entry', 'entries') }} unavailable or protected</p>
        <p v-if="drive?.linked">{{ plural(drive.linked, 'repeated link') }} counted once</p>
        <p v-if="drive?.truncated">Check limit reached. Other files may use space.</p>
        <button v-for="row in rows" :key="row.name" class="item" :class="{ chosen: row.name === selected }" @click="open(row)">
          <NativeAppIcon v-if="artwork(row)" :token="artwork(row)" :name="row.name" :size="48" />
          <CareIcon v-else :name="blockIcon(row.name)" />
          <bdi>{{ row.name }}</bdi>
          <span v-if="row.modified">Latest file · {{ new Date(row.modified).toLocaleDateString() }}</span>
          <span v-else-if="(part || row.name !== unknownLabel) && (!row.skipped || row.files)"
            >{{ row.skipped ? 'At least ' : '' }}{{ plural(row.files, 'file') }}</span
          >
          <span>{{ row.skipped && !row.files ? 'Unknown' : (row.skipped ? 'At least ' : '') + exact(row.logical) }}</span>
        </button>
        <template v-if="largest.length">
          <h3>Largest files in included folders</h3>
          <button
            v-for="(item, index) in largest"
            :key="index"
            class="item"
            @click="
              mode = 'large';
              showList = false;
            "
          >
            <CareIcon :name="blockIcon(item.name)" /><bdi>{{ item.name }}</bdi
            ><span>{{ bytes(item.allocated ?? item.logical) }}</span>
          </button>
        </template>
      </div>
    </template>
    <ModalDialog v-if="asking && asking !== 'snapshots'" :title="'Move to ' + binName + '?'" @close="asking = null">
      <p>
        {{ asking.name }} · {{ bytes(asking.logical)
        }}{{ asking.directory ? ' · ' + plural(asking.files, 'file') + ' with everything inside' : '' }}
      </p>
      <p>You can restore it from {{ binName }}. Space comes back only when you empty {{ binName }}. QuireHut never empties it.</p>
      <div class="care-actions">
        <button type="button" class="btn" @click="asking = null">Cancel</button>
        <button type="button" class="btn primary" data-testid="sc-map-trash-confirm" @click="actOnMapEntry(asking, 'trash')">
          Move to {{ binName }}
        </button>
      </div>
    </ModalDialog>
    <ModalDialog v-if="asking === 'snapshots'" title="Remove older snapshots?" @close="asking = null">
      <p>
        QuireHut asks macOS to free about 10 GB. macOS chooses which local snapshots to delete, and it can be more or less. You
        can no longer restore files from those. Backups on your Time Machine drive stay.
      </p>
      <div class="care-actions">
        <button type="button" class="btn" @click="asking = null">Cancel</button>
        <button
          type="button"
          class="btn danger"
          data-testid="sc-snapshots-confirm"
          :disabled="snapshotBusy"
          @click="loadSnapshots(10 * 1024 ** 3)"
        >
          Remove older snapshots
        </button>
      </div>
    </ModalDialog>
  </div>
</template>
<style scoped>
.scope-prompt {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 4cqw;
  flex: 1;
  padding: 3cqw;
}
.scope-prompt > img {
  width: min(27cqw, 310px);
}
.scope-prompt > div {
  max-width: 510px;
  font-size: clamp(15px, 1.6cqw, 21px);
  line-height: 1.45;
}
.scope-prompt h2 {
  font: 550 clamp(26px, 3.8cqw, 52px)/1.04 var(--display);
  letter-spacing: -0.04em;
}
.scope-buttons,
.tool-trigger {
  display: flex;
  align-items: center;
  gap: 12px;
  flex-wrap: wrap;
}
.scope-buttons button,
.tool-trigger {
  border-radius: 14px;
  padding: 12px 16px;
  background: #ffffff1a;
  color: white;
  font-weight: 500;
}
.scope-buttons .primary-action {
  background: white;
  color: #004059;
}
.tool-trigger {
  width: 100%;
  margin-top: 8px;
  cursor: pointer;
  border: none;
}
.tool-trigger img {
  width: 36px;
}
.tool-trigger span {
  margin-left: auto;
}
.hidden-link {
  display: block;
  color: #a6ffda;
  margin: 4px 0;
}
@container (max-width:600px) {
  .scope-prompt {
    flex-direction: column;
  }
}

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
  flex: 1 0 0;
  min-height: 310px;
  min-height: clamp(310px, 42cqh, 440px);
  max-height: 830px;
  grid-template-rows: minmax(0, 1fr);
}
.map {
  /* The map can shrink as soon as details open. Keep both vertical edges
     tied to its current height, even while the drive is still being measured. */
  contain: layout paint;
  overflow: hidden;
  position: relative;
  min-height: 0;
  min-width: 0;
  margin: -4px;
}
.block {
  container: tile / size;
  position: absolute;
  box-sizing: border-box;
  min-height: 0;
  padding: 4px;
  border: 0;
  display: block;
  text-align: center;
}
.block:hover {
  background: transparent;
}
.block > span {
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
  border-radius: 16px;
  border-radius: clamp(13px, 14cqmin, 27px);
  text-shadow: 0 1px 5px #00344a;
  transition:
    box-shadow 0.16s,
    background-color 0.16s;
}
.block:hover > span,
.block[aria-pressed='true'] > span,
.block:focus-visible > span {
  background-color: #ffffff30;
  box-shadow: inset 0 0 0 3px #7dffc0;
}
.block .care-object {
  flex: 0 1 auto;
  min-height: 0;
  width: min(74%, 156px);
  max-height: calc(100% - 56px);
  width: min(74cqmin, 156px);
  height: min(74cqmin, 156px);
  max-height: max(0px, 100cqh - 68px);
  object-fit: contain;
  filter: drop-shadow(0 8px 8px #00233526);
}
.block.single .care-object {
  width: min(68cqmin, 275px);
  height: min(68cqmin, 275px);
}
.block .native-icon {
  max-width: 100%;
}
@container tile (max-height: 132px) {
  .block .native-icon {
    display: none;
  }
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
  font-size: clamp(13px, 7cqmin, 22px);
  font-weight: 600;
  line-height: 1.28;
}
.block small {
  flex: none;
  max-width: 100%;
  font-size: clamp(13px, 5cqmin, 16px);
  line-height: 1.25;
  text-overflow: ellipsis;
  white-space: nowrap;
  overflow: hidden;
}
@container tile (min-height: 78px) {
  .block bdi {
    white-space: normal;
    overflow-wrap: anywhere;
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
  }
}
@container tile (min-height: 100px) {
  .block bdi {
    -webkit-line-clamp: 3;
  }
}
@container tile (max-height: 91px) {
  .block .care-object {
    display: none;
  }
  .block > span {
    padding: 2px 6px;
  }
}
@container tile (max-height: 58px) and (min-width: 148px) {
  .block > span {
    flex-direction: row;
    gap: 7px;
  }
  .block bdi {
    flex: 0 1 auto;
    min-width: 0;
  }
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
  width: clamp(48px, 3.8cqw, 58px);
  height: clamp(48px, 3.8cqw, 58px);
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
  white-space: normal;
  overflow-wrap: anywhere;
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
    min-height: 280px;
  }
  .waiting :deep(img) {
    max-height: 20cqh;
  }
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
.coverage {
  padding: clamp(14px, 2.4cqw, 38px);
  overflow: auto;
  background: #021e32a6;
  border: 1px solid #ffffff50;
  border-radius: 20px;
  display: flex;
  flex-direction: column;
  align-items: flex-start;
  gap: 14px;
}
.coverage :deep(img) {
  width: clamp(64px, 9cqw, 130px);
}
.coverage p {
  max-width: 62ch;
}
.tools {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(126px, 100%), 1fr));
  gap: 7px;
}
.tools .option {
  display: grid;
  text-align: center;
  justify-items: center;
  align-content: start;
  background: #ffffff0d;
  gap: 4px;
}
.tools .option:hover,
.tools .option[aria-pressed='true'] {
  background: #ffffff26;
}
.tools .option :deep(img) {
  width: clamp(48px, 5.1cqw, 76px);
  height: auto;
}
.block[data-testid='sc-unidentified'] > span {
  background: linear-gradient(140deg, #384e7277, #162d45bb);
}
</style>
