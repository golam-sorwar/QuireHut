<script setup lang="ts">
import { computed, onBeforeUnmount, ref, shallowRef, watch } from 'vue';
import type { AppsInventory } from '@/bindings/AppsInventory';
import type { CareBatch } from '@/bindings/CareBatch';
import type { CareItem } from '@/bindings/CareItem';
import type { CarePlan } from '@/bindings/CarePlan';
import type { CareRecovery } from '@/bindings/CareRecovery';
import type { CareResult } from '@/bindings/CareResult';
import AppIcon from '@/components/AppIcon.vue';
import CareTasks from '../CareTasks.vue';
import CareGuide from '../CareGuide.vue';
import { destinations, type Destination } from '@/lib/system-care/guide';
import CareIcon from '../CareIcon.vue';
import { useCarePlan } from '@/lib/system-care/sharedPlan';
import { appCount } from '@/lib/system-care/scenes';
import IdleQuestion from './IdleQuestion.vue';
import { openNotes, useIdle } from '@/lib/system-care/cleanup/idle';
import CacheCoverage from './CacheCoverage.vue';
import ChangeTimeline from './ChangeTimeline.vue';
import TidyDownloads from '../storage/TidyDownloads.vue';
import TrashReview from './TrashReview.vue';
import ExtraSources from './ExtraSources.vue';
import { careProgress, settings, saveSettings, savingSettings } from '@/lib/store';
import { keyFor, protectedSource } from '@/lib/system-care/check';
import ModalDialog from '@/components/ModalDialog.vue';
import { cacheImpact, consequence, download, needsTypedDelete, busyTools } from '@/lib/system-care/cleanup/impact';
import { call } from '@/lib/bridge';
import { bytes, exact, plural } from '@/lib/format';
import type { SystemCareContext, SystemCareRequest } from '@/lib/system-care/contract';

const props = defineProps<{ context: SystemCareContext; browser?: boolean; safety?: boolean; leftoverPlan?: string }>();
const emit = defineEmits<{ close: []; request: [request: SystemCareRequest] }>();

type Review = 'quick' | 'copies' | 'caches' | 'recovery' | 'leftovers';
type Batch = Omit<CareBatch, 'when'>;
type Change =
  | ({ action: 'move'; plan: string } & Pick<Batch, 'cache' | 'leftover' | 'project' | 'items'>)
  | ({ action: 'restore' | 'discard' | 'trash'; groups?: CareBatch[] } & Batch);
const reading = ref<Review | null>(null);
function countEntries(inventory: AppsInventory | null, kind: 'app' | 'startup' | 'background') {
  const sources = inventory?.sources.filter((source) => source.kind === kind) ?? [];
  const count = appCount({ apps: inventory }, kind);
  const partial = sources.some((s) => s.skipped > 0 || s.state === 'unavailable' || s.state === 'limited');
  return {
    value: count == null ? '—' : count.toLocaleString(),
    partial: count == null || partial,
  };
}
function entryTotals(inventory: AppsInventory | null) {
  return [
    { kind: 'app', icon: 'apps', label: 'Apps & launchers', ...countEntries(inventory, 'app') },
    { kind: 'startup', icon: 'play', label: 'Startup entries', ...countEntries(inventory, 'startup') },
    { kind: 'background', icon: 'layers', label: 'Background entries', ...countEntries(inventory, 'background') },
  ] as const;
}
const entries = shallowRef<ReturnType<typeof entryTotals> | null>(null);
const changing = ref(false);
/** What is done of the running change, and what it is called. */
const work = shallowRef<{ name: string; ids: Set<string>; done: number }>();
watch(
  careProgress,
  (value) => {
    const current = work.value;
    if (!value || !current?.ids.delete(value.item)) return;
    work.value = { ...current, done: current.done + 1 };
  },
  { flush: 'sync' },
);
const doing = { move: 'Moving to Recovery', restore: 'Restoring', discard: 'Deleting', trash: 'Moving to Trash' };
const applying = computed(() => {
  const current = work.value;
  if (!current) return 'Applying your choices…';
  return `${current.name} · ${current.done.toLocaleString()} of ${(current.done + current.ids.size).toLocaleString()}`;
});
const plan = shallowRef<CarePlan | null>(null);
const copies = ref(false);
const selection = ref<number[]>([]);
const offline = ref(true);
const kept = ref(new Set<string>());
const age = ref(0);
const started = ref(0);
const impact = computed(() => {
  const fixed = new Set(kept.value);
  for (const item of plan.value?.items ?? []) if (protectedSource(item.source, settings.careIgnored)) fixed.add(item.source);
  const impact = cacheImpact(copies.value ? [] : (plan.value?.items ?? []), fixed, offline.value, age.value, started.value);
  if (copies.value)
    plan.value?.items.forEach((item, i) => {
      if (!item.decision?.eligible || fixed.has(item.source)) impact.blocked.add(i);
    });
  return impact;
});
const shared = useCarePlan();
const itemLimit = ref(80);
const shownBatch = ref('');
const heldLimit = ref(80);
function combine() {
  if (!shared || !plan.value || !selected.value.length || !enabled.value) return;
  if (
    !shared.add(
      leftover.value ? 'leftovers' : 'copies',
      plan.value,
      selected.value.map((i) => i.id),
    )
  ) {
    message.value = 'Finish the existing review before adding another group.';
    return;
  }
  plan.value = null;
  clearReview();
  shared.review();
}
const trash = ref(false);
const extra = ref(false);
function alwaysLeave(source: string) {
  const key = keyFor(source);
  if (!settings.careIgnored.includes(key) && !savingSettings.value)
    void saveSettings({ careIgnored: [...settings.careIgnored, key] });
}
const categories = computed(() => impact.value.groups);
const hasPackages = computed(() => categories.value.some((group) => download(group.name)));
const selectedSet = computed(() => new Set(selection.value));
const selected = computed(
  () => plan.value?.items.filter((_, index) => selectedSet.value.has(index) && !impact.value.blocked.has(index)) ?? [],
);
function protect(name: string) {
  if (!enabled.value || confirmation.value) return;
  if (kept.value.has(name)) kept.value.delete(name);
  else kept.value.add(name);
}
watch(impact, ({ blocked }) => {
  selection.value = selection.value.filter((index) => !blocked.has(index));
  if (confirmation.value?.action === 'move') closeDialog();
});
const recovery = shallowRef<CareRecovery | null>(null);
const result = shallowRef<CareResult | null>(null);
const undo = shallowRef<Batch | null>(null);
const message = ref('');
const confirmation = shallowRef<Change | null>(null);
const closed = ref(false);
const { question, answer, run: whenIdle } = useIdle();
/** An open program such as Node is asked about on its own, so nothing has to be closed for it. */
const needsClosed = computed(() => {
  const change = confirmation.value;
  if (!change || (!change.cache && !change.leftover && !change.project)) return false;
  return change.action !== 'move' || change.items.some((item) => !item.open);
});
const word = ref('');
const leftover = computed(() => props.leftoverPlan !== undefined);
const enabled = computed(
  () =>
    props.context.visible &&
    !props.context.busy &&
    !reading.value &&
    !changing.value &&
    (!leftover.value || (!!props.leftoverPlan && !props.browser)),
);
const binName = computed(() => (props.context.snapshot?.platform === 'windows' ? 'Recycle Bin' : 'Trash'));
function canDiscard(batch: Batch) {
  return (
    !leftover.value &&
    !props.browser &&
    batch.cache &&
    !batch.leftover &&
    !batch.project &&
    batch.items.every((item) => item.decision?.discardable ?? item.discardable) &&
    !batch.items.some((item) => protectedSource(item.source, settings.careIgnored))
  );
}
function canTrash(batch: Batch) {
  return !props.browser && !batch.cache && !batch.items.some((item) => protectedSource(item.source, settings.careIgnored));
}
function heldName(batch: CareBatch) {
  if (batch.project) return 'Project builds';
  if (batch.leftover) return 'App leftovers';
  if (batch.cache) return 'Cache';
  return batch.items.some((item) => item.keeper) ? 'Copies' : 'Build folders and installers';
}
const discardNeedsWord = computed(() => confirmation.value?.action === 'discard' && needsTypedDelete(confirmation.value.items));
const ready = computed(() => {
  const change = confirmation.value;
  if (!enabled.value || !change?.items.length) return false;
  if (change.action === 'discard') return canDiscard(change) && (!needsTypedDelete(change.items) || word.value === 'DELETE');
  if (change.action === 'trash') return canTrash(change);
  return !needsClosed.value || closed.value;
});
const metric = computed(() => {
  if (plan.value) return { value: bytes(total(plan.value.items)), caption: 'Available to review' };
  if (recovery.value)
    return { value: bytes(recovery.value.batches.reduce((sum, entry) => sum + total(entry.items), 0)), caption: 'In Recovery' };
  if (undo.value) return { value: bytes(total(undo.value.items)), caption: 'Moved to Recovery' };
  if (result.value) return { value: result.value.outcomes.length.toLocaleString(), caption: 'Items processed' };
  return { value: '—', caption: '' };
});
const tasks = [
  {
    id: 'caches',
    testId: 'sc-caches',
    icon: 'layers',
    title: 'Check caches',
    hint: 'Review old downloads and thumbnails. Protect offline work.',
  },
  {
    id: 'copies',
    testId: 'sc-copies',
    icon: 'compare',
    title: 'Check copies',
    hint: 'Choose files to compare. Keep one copy of each match.',
  },
  {
    id: 'recovery',
    testId: 'sc-recovery',
    icon: 'history',
    title: 'Open Recovery',
    hint: 'Restore files you moved or review a cache before deleting it.',
  },
  {
    id: 'protected',
    icon: 'shield',
    title: 'What stays safe?',
    hint: 'See unsaved work and files QuireHut keeps out of cleanup.',
  },
  { id: 'extra', icon: 'apps', title: 'Developer & AI tools', hint: 'Check one project, app caches and local models.' },
  { id: 'trash', icon: 'trash', title: 'Review Trash', hint: 'Check the size and open the system bin.' },
  { id: 'guide', icon: 'checklist', title: 'What would you like help with?', hint: '', hidden: true },
  { id: 'quick', icon: 'scan', title: 'Quick scan', hint: '', hidden: true },
  { id: 'result', icon: 'check', title: 'What changed', hint: '', hidden: true },
] as const;
const protectedWork = ref(false);
const guide = ref(false);
function follow(key: Destination) {
  if (!enabled.value || !guide.value) return;
  const [section, task] = destinations[key];
  guide.value = false;
  if (section === 'cleanup') chooseTask(task);
  else if (section === 'apps') emit('request', { type: 'inventory', kind: task });
  else emit('request', { type: 'navigate', section, task });
}
const requested = ref<Review>('caches');
const screen = computed(() => {
  if (trash.value) return 'trash';
  if (extra.value) return 'extra';
  if (guide.value) return 'guide';
  if (protectedWork.value) return 'protected';
  if (result.value || changing.value) return 'result';
  if (reading.value || plan.value || recovery.value || message.value) return requested.value;
  return '';
});
function chooseTask(name: string) {
  if (changing.value || confirmation.value) return;
  if (!name) return exitReview();
  if (props.safety && name !== 'recovery') return;
  if (name === 'guide') guide.value = true;
  else if (name === 'quick') void review('quick');
  else if (name === 'trash') trash.value = true;
  else if (name === 'extra') extra.value = true;
  else if (name === 'protected') protectedWork.value = true;
  else if (name === 'caches' || name === 'copies' || name === 'recovery') void review(name);
}

const progress = {
  quick: 'Checking app entries and caches…',
  recovery: 'Checking Recovery…',
  copies: 'Comparing files…',
  caches: 'Checking caches…',
  leftovers: 'Checking app cache…',
};
const restoringAll = computed(() => confirmation.value?.action === 'restore' && !!confirmation.value.groups);
const shownItems = ref(80);
const restoringOne = computed(() => confirmation.value?.action === 'restore' && confirmation.value.items.length === 1);
const titles = computed(() => ({
  move: 'Move to Recovery?',
  restore: 'Restore this batch?',
  discard: 'Permanently delete this cache batch?',
  trash: 'Move to ' + binName.value + '?',
}));
const buttons = computed(() => ({
  move: 'Move to Recovery',
  restore: 'Restore batch',
  discard: 'Delete permanently',
  trash: 'Move to ' + binName.value,
}));
const status: Record<string, string> = {
  moved: 'Moved to Recovery',
  restored: 'Restored',
  trashed: 'In Trash',
  conflict: 'Name in use · Nothing replaced',
  skipped: 'Skipped · Check Recovery',
  stopped: 'You stopped this · Left where it was',
  untrashed: 'Trash did not take it · Still in Recovery',
  'in-use': 'Left alone · Close the tool that uses it first',
  ask: 'Left alone · Something may be installing',
  unverified: 'Change unverified · Inspect Recovery',
  discarded: 'Permanently deleted',
};
let id = '';
let expires = 0;
let timer: ReturnType<typeof setTimeout>;
let visit = 0;

function total(items: CareItem[]) {
  return items.reduce((sum, item) => sum + item.bytes, 0);
}

function dismiss(review: CarePlan | null) {
  if (review?.items.length) void call('careDismiss', { plan: review.plan }).catch(() => {});
}

function exitReview() {
  if (props.safety) emit('close');
  else clear();
}
function closeDialog() {
  shownItems.value = 80;
  confirmation.value = null;
  closed.value = false;
  word.value = '';
}

function clearReview() {
  if (reading.value && reading.value !== 'recovery') void call('cancelSystemCare', { id }).catch(() => {});
  id = '';
  reading.value = null;
  clearTimeout(timer);
  dismiss(plan.value);
  plan.value = null;
  entries.value = null;
  recovery.value = null;
  selection.value = [];
  kept.value.clear();
  offline.value = true;
  age.value = 0;
  message.value = '';
  closeDialog();
}

function clear() {
  trash.value = false;
  extra.value = false;
  guide.value = false;
  protectedWork.value = false;
  clearReview();
  result.value = undo.value = null;
}

function leave() {
  visit++;
  answer(false);
  clear();
}

// Another tab in front changes nothing here: a check, a selection, a question and a result all wait.
watch([() => props.context.tabId, () => props.browser, () => props.leftoverPlan], leave, { flush: 'sync' });
// The automatic release works in the background, so a list of what is held can be old by now.
watch(
  () => props.context.visible,
  async (shown) => {
    if (!shown || !recovery.value || confirmation.value || reading.value || changing.value) return;
    const current = id;
    const records = await call('careRecovery').catch(() => null);
    if (records && current === id && recovery.value && !confirmation.value) recovery.value = records;
  },
);
// A refreshed snapshot invalidates previews. The outcome of a completed change is still useful.
watch([() => props.context.revision, () => props.context.folder?.grant, () => props.context.recursive], clearReview);
onBeforeUnmount(leave);

function expire() {
  clearReview();
  message.value = 'This review expired. Check again before moving anything.';
}

async function review(kind: Review) {
  if (!enabled.value || confirmation.value || (props.browser && kind !== 'caches') || leftover.value !== (kind === 'leftovers'))
    return;
  clear();
  const current = crypto.randomUUID();
  id = current;
  requested.value = kind;
  reading.value = kind;
  try {
    if (kind === 'recovery') {
      const records = await call('careRecovery');
      if (current === id) recovery.value = records;
      return;
    }
    let next: CarePlan | null;
    if (kind === 'quick') {
      // Keep counts only. No selections or subsequent moves are implied by this scan.
      const counts = call('careApps')
        .then(entryTotals)
        .catch(() => entryTotals(null));
      const [summary, caches] = await Promise.all([counts, call('careCaches', { id, browser: false }).catch(() => null)]);
      if (current !== id) return dismiss(caches);
      entries.value = summary;
      if (!caches) {
        message.value = 'Could not check caches. Close the apps that use them and try again.';
        return;
      }
      next = caches;
    } else if (kind === 'leftovers') {
      if (!props.leftoverPlan) return;
      next = await call('careLeftovers', { id, plan: props.leftoverPlan });
    } else {
      next = kind === 'copies' ? await call('careCopies', { id }) : await call('careCaches', { id, browser: !!props.browser });
    }
    if (current !== id) return dismiss(next);
    if (!next) return;
    copies.value = kind === 'copies';
    started.value = Date.now();
    plan.value = next;
    if (next.items.length) {
      itemLimit.value = 80;
      expires = Date.now() + 300_000;
      timer = setTimeout(expire, 300_000);
    }
  } catch {
    if (current !== id) return;
    message.value =
      kind === 'copies'
        ? 'Could not compare these files. Choose 2 to 128 local files and try again.'
        : kind === 'recovery'
          ? 'Could not read Recovery. Wait for any changes to finish and try again.'
          : kind === 'leftovers'
            ? 'Could not verify leftovers. Close the app and check its removal again.'
            : 'Could not check these caches. Close the apps that use them and try again.';
  } finally {
    if (current === id) reading.value = null;
  }
}

function chosen(indices: number[]) {
  return indices.length > 0 && indices.every((i) => selectedSet.value.has(i));
}
function toggle(indices: number[]) {
  if (!enabled.value || confirmation.value || !indices.length) return;
  const skip = new Set(indices);
  const keep = selection.value.filter((n) => !skip.has(n));
  selection.value = chosen(indices) ? keep : [...keep, ...indices];
}
function setAutoRelease(event: Event) {
  const value = Number((event.target as HTMLSelectElement).value);
  const days = value === 7 || value === 30 ? value : undefined;
  void saveSettings({ careAutoReleaseDays: days });
}
async function showRecovery() {
  try {
    await call('careShowRecovery');
  } catch {
    message.value = 'Could not show Recovery. Check folder permissions.';
  }
}
function preview() {
  if (!enabled.value || !plan.value || !selected.value.length) return;
  if (Date.now() >= expires) return expire();
  confirmation.value = {
    action: 'move',
    plan: plan.value.plan,
    cache: !copies.value && !leftover.value,
    leftover: leftover.value,
    items: selected.value,
  };
}

async function openTrash() {
  try {
    await call('careOpenTrash');
  } catch {
    message.value = 'Could not open ' + binName.value + '. Open it in your file manager.';
  }
}
function inspect(batch: Batch, action: 'restore' | 'discard' | 'trash') {
  if (!enabled.value || (action === 'discard' && !canDiscard(batch)) || (action === 'trash' && !canTrash(batch))) return;
  confirmation.value = { ...batch, action };
}

function inspectAll() {
  const groups = recovery.value?.batches;
  if (!enabled.value || confirmation.value || !groups || groups.length < 2) return;
  confirmation.value = {
    action: 'restore',
    batch: '',
    groups,
    cache: groups.some((g) => g.cache || g.leftover || g.project),
    items: groups.flatMap((g) => g.items),
  };
}
async function restoreGroups(groups: CareBatch[], current: number): Promise<CareResult> {
  const outcomes: CareResult['outcomes'] = [];
  for (const group of groups) {
    if (stopped || current !== visit) {
      for (const { id, source, name, bytes } of group.items)
        outcomes.push({ id, name: source + ' · ' + name, bytes, status: 'stopped' });
      continue;
    }
    sent = group.batch;
    try {
      const reply = await call('careRestore', { batch: group.batch, items: group.items.map((i) => i.id) });
      const byId = new Map(reply.outcomes.map((o) => [o.id, o]));
      for (const item of group.items) {
        const outcome = byId.get(item.id);
        const verified =
          reply.batch === group.batch &&
          byId.size === group.items.length &&
          reply.outcomes.length === group.items.length &&
          outcome?.bytes === item.bytes;
        outcomes.push({
          id: item.id,
          name: item.source + ' · ' + item.name,
          bytes: item.bytes,
          status:
            verified && ['restored', 'conflict', 'skipped', 'stopped'].includes(outcome.status) ? outcome.status : 'unverified',
        });
      }
    } catch {
      for (const { id, source, name, bytes } of group.items)
        outcomes.push({ id, name: source + ' · ' + name, bytes, status: 'unverified' });
    }
  }
  return { batch: '', outcomes };
}
/** What already moved stays moved. Everything else stays in place. */
function stopMoves() {
  stopped = true;
  // While a question is open, no change runs that could be stopped.
  const asked = !!question.value;
  answer(false);
  if (!asked) void call('cancelSystemCare', { id: 'care-moves', change: sent }).catch(() => {});
}
let stopped = false;
/** The plan or batch of the change that was sent last. A Stop names it, so it never reaches another one. */
let sent = '';
async function confirm() {
  const change = confirmation.value;
  if (!change || !ready.value) return;
  if (change.action === 'move') {
    if (change.plan !== plan.value?.plan || Date.now() >= expires) return expire();
    // Applying a plan consumes it. Never send a racing dismissal for the same plan.
    plan.value = null;
  }
  const current = visit;
  clear();
  changing.value = true;
  work.value = {
    name: change.action === 'trash' ? 'Moving to ' + binName.value : doing[change.action],
    ids: new Set(change.items.map((item) => item.id)),
    done: 0,
  };
  stopped = false;
  sent = change.action === 'move' ? change.plan : change.batch;
  const ended = () => stopped || current !== visit;
  try {
    const reply =
      change.action === 'move'
        ? await whenIdle(
            change.items,
            (items) => call('careApply', { plan: change.plan, items: items.map((item) => item.id) }),
            ended,
          )
        : change.action === 'restore'
          ? change.groups
            ? await restoreGroups(change.groups, current)
            : await call('careRestore', { batch: change.batch, items: change.items.map((item) => item.id) })
          : change.action === 'trash'
            ? await whenIdle(
                change.items,
                (items) => call('careTrashItems', { batch: change.batch, items: items.map((item) => item.id) }),
                ended,
              )
            : await whenIdle(
                change.items,
                (items) =>
                  call('careDiscardCache', {
                    batch: change.batch,
                    items: items.map((item) => item.id),
                    confirmation: needsTypedDelete(change.items) ? 'DELETE' : 'CONFIRM',
                  }),
                ended,
              );
    if (change.action === 'move' && !reply.batch) void call('careDismiss', { plan: change.plan }).catch(() => {});
    if (current !== visit) return;
    result.value = reply;
    message.value = busyTools(change.items, reply.outcomes);
    if (change.action === 'move') {
      // The broker returns one outcome per selected item in plan order. Names can repeat.
      const items = change.items.filter((_, index) => reply.outcomes[index]?.status === 'moved');
      if (items.length) undo.value = { batch: reply.batch, cache: change.cache, leftover: change.leftover, items };
    }
    // An inventory refresh unmounts the removed app and would hide immediate undo.
    if (!leftover.value) emit('request', { type: 'refresh' });
  } catch {
    if (current !== visit) return;
    if (change.action === 'move') void call('careDismiss', { plan: change.plan }).catch(() => {});
    message.value = 'Could not verify the change. Open Recovery before trying again.';
  } finally {
    changing.value = false;
    work.value = undefined;
  }
}
/** Only these have a date. The rest of the group stays until the person acts. */
function leaving(batch: CareBatch) {
  return batch.items.filter((item) => item.releases && !protectedSource(item.source, settings.careIgnored)).length;
}
const day = (at: number) => new Date(at).toLocaleDateString(undefined, { dateStyle: 'medium' });
const releasing = computed(() =>
  confirmation.value?.action === 'move' && settings.careAutoReleaseDays
    ? confirmation.value.items.filter((item) => item.releases).length
    : 0,
);
</script>

<template>
  <template v-if="!browser && !leftover">
    <slot v-if="!screen" />
    <div v-if="!screen && !safety" class="care-actions">
      <button class="btn" data-testid="sc-guide" @click="guide = true">Guide me</button
      ><button class="btn" data-testid="sc-quick" @click="review('quick')">Quick scan</button>
    </div>
    <CareTasks
      :guided-task="context.guidedTask"
      :model-value="screen"
      :section="safety ? 'Recovery' : 'System Cleanup'"
      :items="safety ? tasks.filter((t) => t.id === 'recovery' || t.id === 'result') : tasks"
      :disabled="changing || !!confirmation || (!screen && !enabled)"
      @update:model-value="chooseTask"
    >
      <template #actions>
        <span v-if="metric.value !== '—' && metric.value !== '0 B'" class="task-size"
          >{{ metric.value }} · {{ metric.caption }}</span
        >
      </template>
    </CareTasks>
    <TrashReview v-if="screen === 'trash'" :context="context" />
    <ExtraSources v-if="screen === 'extra'" :context="context" @request="emit('request', $event)" />
    <CareGuide v-if="screen === 'guide'" :context="context" @open="follow" />
    <slot v-if="screen === 'protected'" name="protected" />
  </template>
  <div v-if="entries" class="scan-summary" data-testid="sc-quick-results" role="group" aria-label="App inventory summary">
    <button
      v-for="row in entries"
      :key="row.label"
      type="button"
      :disabled="!enabled"
      @click="emit('request', { type: 'inventory', kind: row.kind, refresh: true })"
    >
      <span class="symbol"><AppIcon :name="row.icon" :size="20" /></span>
      <span
        >{{ row.label }}<small v-if="row.partial">{{ row.value === '—' ? ' · Unavailable' : ' · Partial' }}</small></span
      >
      <span
        ><small v-if="row.partial && row.value !== '—'">At least </small><strong>{{ row.value }}</strong></span
      >
      <AppIcon name="chevron" :size="15" />
    </button>
  </div>
  <div
    v-if="leftover || browser || reading || changing || message || plan || result || recovery"
    class="care-card"
    role="group"
    :aria-label="leftover ? 'App leftovers' : browser ? 'Browser cache' : 'Cleanup review'"
    :aria-busy="!!reading || changing"
  >
    <div v-if="leftover" class="care-actions">
      <AppIcon name="layers" :size="22" />
      <div class="grow">
        <h3>App leftovers</h3>
        <p class="hint">Only supported cache files at least 30 days old. Move to Recovery and undo later.</p>
      </div>
      <button type="button" class="btn" :disabled="!enabled" data-testid="sc-leftovers" @click="review('leftovers')">
        <AppIcon name="scan" :size="17" />Check leftovers
      </button>
    </div>
    <div v-else-if="browser" class="care-actions">
      <AppIcon name="layers" :size="22" />
      <div class="grow">
        <h3>Browser cache</h3>
        <p class="hint">
          Quit browsers first. Checks files at least 7 days old. Some browsers on Windows keep one packed cache that moves as a
          whole, with newer files.
        </p>
      </div>
      <button type="button" class="btn" :disabled="!enabled" data-testid="sc-browser-cache" @click="review('caches')">
        <AppIcon name="scan" :size="17" />Check browser cache
      </button>
    </div>
    <div v-if="reading || changing" class="care-actions">
      <div class="grow">
        <p role="status">{{ reading ? progress[reading] : applying }}</p>
        <div class="progress unknown" aria-hidden="true"><i /></div>
      </div>
      <button v-if="reading && reading !== 'recovery'" type="button" class="btn" data-testid="sc-clean-stop" @click="clear">
        Stop check
      </button>
      <button v-else-if="changing" type="button" class="btn" data-testid="sc-changing-stop" @click="stopMoves">Stop</button>
    </div>
    <IdleQuestion v-if="question" :question="question" @answer="answer" />
    <p v-if="message" class="care-note" role="alert">{{ message }}</p>
    <div v-if="message && !plan && !result" class="care-actions">
      <button
        v-if="!browser && !leftover"
        class="btn"
        :data-testid="'sc-' + requested"
        :disabled="!enabled"
        type="button"
        @click="review(requested)"
      >
        Try again
      </button>
      <button class="btn quiet" type="button" @click="clear">Dismiss</button>
    </div>

    <template v-if="plan">
      <div class="care-actions">
        <strong class="grow" role="status">{{
          plan.items.length
            ? plural(plan.items.length, 'item to review', 'items to review')
            : 'No eligible items found in this check.'
        }}</strong>
        <button type="button" class="btn quiet" data-testid="sc-clean-dismiss" @click="clear">
          <AppIcon name="close" :size="16" />Close review
        </button>
      </div>
      <p v-if="plan.limited || plan.skipped" class="hint">
        <strong v-if="plan.limited">Partial review. A check limit was reached. </strong>
        <template v-if="plan.skipped"
          >{{ plural(plan.skipped, 'item') }} left out{{ copies ? ', including the files kept for comparison' : '' }}.</template
        >
      </p>
      <CacheCoverage v-if="!copies && !leftover" :drive="context.drive" :plans="[plan]" />
      <p v-for="n in openNotes(plan.items)" :key="n.program" class="care-note">{{ n.words }}</p>
      <details v-if="plan.sources.length" :open="leftover">
        <summary>{{ leftover ? 'App cache check' : 'Cache locations checked' }}</summary>
        <ul class="care-list scroll" tabindex="0">
          <li v-for="(source, index) in plan.sources" :key="index">
            <bdi class="grow">{{ source.name }}</bdi>
            <span
              >{{ source.status
              }}<template v-if="source.count || source.status === 'Checked'"> · {{ plural(source.count, 'item') }}</template>
              <template v-if="source.waiting?.recent"> · {{ bytes(source.waiting.recent) }} too recent</template>
              <template v-if="source.waiting?.locked"> · {{ bytes(source.waiting.locked) }} locked</template></span
            >
          </li>
        </ul>
      </details>
      <template v-if="plan.items.length">
        <p v-if="copies" class="hint">
          Check both names. Tags, permissions and project links can differ. Keep any file you cannot identify.
        </p>
        <p v-else-if="browser" class="hint">
          Pages may need to download again. Cookies, passwords, history and sessions stay outside this check.
        </p>
        <p v-else-if="leftover" class="hint">
          Quit the app and its background tools first. Settings and documents stay in place.
        </p>
        <div v-if="categories.length" class="impact">
          <div class="care-actions">
            <AppIcon name="shield" :size="19" />
            <span class="grow">{{
              impact.blocked.size ? bytes(impact.protectedBytes) + ' protected' : 'Protect items in this review'
            }}</span>
            <label class="row">
              <select v-model.number="age" aria-label="Minimum cache age" class="select" :disabled="!enabled">
                <option :value="0">All eligible ages</option>
                <option v-if="browser" :value="30">30 days or older</option>
                <option :value="90">90 days or older</option>
                <option :value="180">180 days or older</option>
                <option :value="365">One year or older</option>
              </select>
            </label>
          </div>
          <label v-if="hasPackages" class="row">
            <input v-model="offline" type="checkbox" data-testid="sc-protect-downloads" :disabled="!enabled" />
            Keep package downloads for offline use
          </label>
          <p v-if="hasPackages && !offline" class="hint">
            These downloads may be needed on your next build. Check access to replacements first.
          </p>
          <p v-else-if="browser" class="hint">Use the lock to keep a profile out of this move.</p>
        </div>
        <div v-if="categories.length" class="categories" aria-label="Select by cache" role="group">
          <div v-for="group in categories" :key="group.name" class="source" :class="{ protected: group.protected }">
            <button
              type="button"
              class="group"
              :disabled="!enabled || !group.indices.length"
              :aria-pressed="chosen(group.indices) ? true : group.indices.some((i) => selection.includes(i)) ? 'mixed' : false"
              @click="toggle(group.indices)"
              data-testid="sc-cache-group"
            >
              <span class="row"
                ><AppIcon :name="group.protected ? 'shield' : chosen(group.indices) ? 'check' : 'layers'" :size="17" /><bdi>{{
                  group.name
                }}</bdi></span
              >
              <span class="hint"
                >{{ plural(group.count, 'item') }} · {{ bytes(group.size) }} ·
                {{ group.protected ? 'Protected' : group.indices.length + ' available' }}</span
              >
              <span class="share" aria-hidden="true"
                ><i :style="{ width: (group.size / Math.max(1, total(plan.items))) * 100 + '%' }"
              /></span>
              <span class="hint">{{ consequence(group.name, !!browser, leftover) }}</span>
            </button>
            <button
              type="button"
              class="btn quiet protect"
              :disabled="!enabled || (offline && download(group.name))"
              :aria-label="'Protect ' + group.name + ' in this review'"
              :aria-pressed="group.protected"
              :title="group.protected ? 'Protected in this review' : 'Protect in this review'"
              @click="protect(group.name)"
              data-testid="sc-protect-source"
            >
              <AppIcon :name="group.protected ? 'lock' : 'unlock'" :size="17" />
            </button>
          </div>
        </div>
        <div v-if="categories.length" class="care-actions">
          <button
            v-for="group in categories.filter((g) => !settings.careIgnored.includes(keyFor(g.name)))"
            :key="group.name"
            class="btn quiet"
            type="button"
            :disabled="!enabled || !!savingSettings"
            @click="alwaysLeave(group.name)"
          >
            <AppIcon name="shield" :size="16" />Always leave {{ keyFor(group.name) }}
          </button>
        </div>
        <ul class="care-list scroll" aria-label="Items available to move">
          <li v-for="(item, index) in plan.items.slice(0, itemLimit)" :key="item.id">
            <label class="row grow">
              <input
                v-model="selection"
                type="checkbox"
                :value="index"
                :disabled="!enabled || impact.blocked.has(index)"
                data-testid="sc-clean-item"
              />
              <span class="grow item">
                <strong
                  ><bdi>{{ copies ? item.name : item.source }}</bdi></strong
                >
                <span v-if="impact.blocked.has(index)" class="hint">{{
                  (!item.decision?.eligible && item.decision?.reason) || 'Protected in this review'
                }}</span>
                <span v-if="item.keeper"
                  >Keep <bdi>{{ item.keeper }}</bdi></span
                >
                <span class="hint"
                  ><bdi>{{ copies ? item.source : item.name }}</bdi> ·
                  {{ item.modified ? 'Modified ' + new Date(item.modified).toLocaleString() : 'Date unknown' }}</span
                >
              </span>
              <span class="num" :title="exact(item.bytes)">{{ bytes(item.bytes) }}</span>
            </label>
          </li>
        </ul>
        <button v-if="plan.items.length > itemLimit" class="btn" @click="itemLimit += 80">Show more files</button>
        <div class="care-actions selection-bar">
          <div class="grow">
            <strong class="num" role="status"
              >{{ selected.length }} selected · {{ bytes(total(selected)) }} of {{ bytes(total(plan.items)) }}</strong
            >
            <div class="progress" aria-hidden="true">
              <i :style="{ width: (total(selected) / Math.max(1, total(plan.items))) * 100 + '%' }" />
            </div>
            <p class="hint">Review expires after 5 minutes</p>
          </div>
          <button
            v-if="shared && (copies || leftover) && selected.length"
            class="btn"
            :disabled="!enabled"
            data-testid="sc-add-plan"
            @click="combine"
          >
            Add to shared review
          </button>
          <button v-if="selected.length" type="button" class="btn quiet" :disabled="!enabled" @click="selection = []">
            Clear selection
          </button>
          <button
            type="button"
            class="btn primary"
            data-testid="sc-clean-preview"
            :disabled="!enabled || !selected.length"
            @click="preview"
          >
            <AppIcon name="scan" :size="16" />Preview move…
          </button>
        </div>
      </template>
    </template>

    <template v-if="recovery && !browser && !leftover">
      <div class="care-actions">
        <strong class="grow" role="status">{{
          recovery.batches.length
            ? plural(recovery.batches.length, 'batch in Recovery', 'batches in Recovery')
            : 'No verified batches found.'
        }}</strong>
        <button
          type="button"
          class="btn primary"
          v-if="recovery.batches.length > 1"
          :disabled="!enabled"
          data-testid="sc-restore-groups"
          @click="inspectAll"
        >
          Restore all verified files…
        </button>
        <button type="button" class="btn quiet" @click="exitReview">Close Recovery</button>
      </div>
      <ChangeTimeline />
      <TidyDownloads :context="context" history-only />
      <div class="care-actions">
        <label class="row grow">
          <span>Auto-release held caches</span>
          <select
            class="select"
            data-testid="sc-auto-release"
            aria-label="Auto-release held caches"
            :value="settings.careAutoReleaseDays ?? 0"
            :disabled="!enabled || !!savingSettings"
            @change="setAutoRelease"
          >
            <option :value="0">Off</option>
            <option :value="7">After 7 days</option>
            <option :value="30">After 30 days</option>
          </select>
        </label>
      </div>
      <p class="hint">
        Covers only caches that rebuild themselves, such as compiled scripts, browser page caches and build caches. Logs, reports,
        temporary files, package downloads, copies, app leftovers and project builds stay until you act. Your choice counts for
        what you move from now on. Groups you already hold keep the date they show, or stay if they show none. Off keeps
        everything. QuireHut frees expired caches in the background, once your clock has run steadily for 15 minutes. Opening
        Recovery deletes nothing.
      </p>
      <p v-if="recovery.released" class="care-note" role="status" data-testid="sc-released">
        {{ plural(recovery.released, 'held cache', 'held caches') }} released since you opened QuireHut, as you chose above.
      </p>
      <p v-if="recovery.unavailable" class="care-note">
        {{ plural(recovery.unavailable, 'entry', 'entries') }} unavailable or changed. Only verified items are shown.
        <button type="button" class="btn" :disabled="!enabled" @click="showRecovery">
          <AppIcon name="folder" :size="16" />Show Recovery folder
        </button>
      </p>
      <p v-if="recovery.batches.length" class="hint">
        Restore a batch to its original locations, or move held copies, app leftovers and project builds to {{ binName }}. Files
        with names already in use stay in Recovery.
      </p>
      <div v-for="batch in recovery.batches" :key="batch.batch" class="batch">
        <CareIcon name="safety" style="width: 48px" />
        <details
          class="grow"
          :open="shownBatch === batch.batch"
          @toggle="
            (e) => {
              if ((e.target as HTMLDetailsElement).open) {
                shownBatch = batch.batch;
                heldLimit = 80;
              } else if (shownBatch === batch.batch) shownBatch = '';
            }
          "
        >
          <summary>
            <strong>{{ heldName(batch) }} · {{ new Date(batch.when).toLocaleString() }}</strong>
            <span class="hint"> · {{ plural(batch.items.length, 'item') }} · {{ bytes(total(batch.items)) }}</span>
            <span v-if="batch.expires && leaving(batch)" class="hint" data-testid="sc-expires">
              · {{ leaving(batch) < batch.items.length ? plural(leaving(batch), 'item') + ' released' : 'Released' }} after
              {{ day(batch.expires) }}</span
            >
          </summary>
          <ul class="care-list scroll" tabindex="0">
            <li v-for="item in shownBatch === batch.batch ? batch.items.slice(0, heldLimit) : []" :key="item.id">
              <span class="grow item"
                ><bdi>{{ item.name }}</bdi
                ><bdi class="hint">{{ item.source }}</bdi></span
              >
              <span class="num" :title="exact(item.bytes)">{{ bytes(item.bytes) }}</span>
              <button
                class="btn quiet"
                :disabled="!enabled"
                data-testid="sc-restore-one"
                @click="inspect({ ...batch, items: [item] }, 'restore')"
              >
                Restore file
              </button>
            </li>
          </ul>
          <button v-if="batch.items.length > heldLimit" class="btn" @click="heldLimit += 80">Show more files</button>
        </details>
        <div class="care-actions">
          <button type="button" class="btn" :disabled="!enabled" data-testid="sc-restore" @click="inspect(batch, 'restore')">
            <AppIcon name="history" :size="16" />Restore…
          </button>
          <button
            v-if="canDiscard(batch)"
            type="button"
            class="btn"
            :disabled="!enabled"
            data-testid="sc-discard"
            @click="inspect(batch, 'discard')"
          >
            <AppIcon name="trash" :size="16" />Review deletion…
          </button>
          <button
            v-if="canTrash(batch)"
            type="button"
            class="btn"
            :disabled="!enabled"
            data-testid="sc-trash-batch"
            @click="inspect(batch, 'trash')"
          >
            <AppIcon name="trash" :size="16" />Move to {{ binName }}…
          </button>
        </div>
      </div>
    </template>

    <div v-if="result" class="stack" data-testid="sc-clean-results">
      <div class="care-actions">
        <strong class="grow" role="status">Last change · {{ plural(result.outcomes.length, 'item') }}</strong>
        <button
          v-if="undo"
          type="button"
          class="btn primary"
          data-testid="sc-clean-undo"
          :disabled="!enabled"
          @click="inspect(undo, 'restore')"
        >
          <AppIcon name="undo" :size="17" />Undo move…
        </button>
        <button v-if="undo && canDiscard(undo)" type="button" class="btn" :disabled="!enabled" @click="inspect(undo, 'discard')">
          Review deletion · {{ bytes(total(undo.items)) }}
        </button>
        <button
          v-if="undo && canTrash(undo)"
          type="button"
          class="btn"
          data-testid="sc-trash-batch"
          :disabled="!enabled"
          @click="inspect(undo, 'trash')"
        >
          <AppIcon name="trash" :size="16" />Move to {{ binName }} · {{ bytes(total(undo.items)) }}
        </button>
        <button type="button" class="btn quiet" @click="exitReview">Close results</button>
      </div>
      <ul v-if="result.outcomes.length" class="care-list scroll" tabindex="0">
        <li v-for="(item, index) in result.outcomes" :key="index">
          <bdi class="grow">{{ item.name }}</bdi>
          <span class="num" :title="exact(item.bytes)">{{ bytes(item.bytes) }}</span>
          <span
            class="badge"
            :class="
              ['conflict', 'skipped', 'stopped', 'untrashed', 'in-use', 'ask'].includes(item.status) ||
              item.status === 'unverified'
                ? 'warn'
                : 'good'
            "
            >{{ status[item.status] ?? 'Unverified' }}</span
          >
        </li>
      </ul>
      <p v-else class="hint">No available items. Open Recovery to check what remains.</p>
      <p v-if="result.availableChange != null" class="care-note" data-testid="sc-space-change">
        <AppIcon name="layers" :size="16" /> Free space
        {{
          result.availableChange === 0
            ? 'unchanged'
            : (result.availableChange > 0 ? 'up ' : 'down ') + bytes(Math.abs(result.availableChange))
        }}
        on the Recovery drive. Other activity can affect this reading.
      </p>
      <p v-else-if="result.outcomes.some((item) => item.status === 'discarded')" class="hint">
        Change in free space unavailable.
      </p>
      <div v-if="result.outcomes.some((item) => item.status === 'trashed')" class="care-actions">
        <p class="care-note grow">
          Moved to {{ binName }}. Space comes back only when you empty {{ binName }}. QuireHut never empties it.
        </p>
        <button type="button" class="btn" data-testid="sc-open-trash" :disabled="!enabled" @click="openTrash">
          <AppIcon name="trash" :size="16" />Open {{ binName }}
        </button>
      </div>
      <p v-if="undo" class="hint">
        Ready to free {{ bytes(total(undo.items)) }}. Held in Recovery until you free the space or move to {{ binName }}, even
        after a restart.
      </p>
      <p
        v-if="
          result.outcomes.some((item) => item.status === 'skipped' || item.status === 'conflict' || item.status === 'unverified')
        "
        class="care-note"
      >
        Some files may have changed, be in use or be on another drive. Check Recovery before trying again. Existing files are
        never replaced.
      </p>
    </div>
    <details v-if="browser && !leftover">
      <summary>What stays protected?</summary>
      <p class="hint">
        This check excludes cookies, passwords, history and sessions. Pages may need to download again. Undo previous moves in
        System Cleanup under Recovery.
      </p>
      <button
        type="button"
        class="btn quiet"
        :disabled="!enabled"
        @click="emit('request', { type: 'navigate', section: 'cleanup' })"
      >
        Open System Cleanup
      </button>
    </details>

    <ModalDialog
      v-if="confirmation && context.visible"
      :title="restoringAll ? 'Restore all verified files?' : restoringOne ? 'Restore this file?' : titles[confirmation.action]"
      @close="closeDialog"
    >
      <strong class="num">{{ plural(confirmation.items.length, 'item') }} · {{ exact(total(confirmation.items)) }}</strong>
      <ul class="care-list scroll" tabindex="0" aria-label="Items in this change" data-testid="sc-clean-summary">
        <li v-for="(item, index) in confirmation.items.slice(0, shownItems)" :key="index">
          <span class="grow item">
            <bdi>{{ item.name }}</bdi>
            <span v-if="item.keeper && confirmation.action === 'move'" class="hint"
              >Keep <bdi>{{ item.keeper }}</bdi></span
            >
            <bdi v-else class="hint">{{ item.source }}</bdi>
          </span>
          <span class="num">{{ exact(item.bytes) }}</span>
        </li>
      </ul>
      <button class="btn" v-if="confirmation.items.length > shownItems" @click="shownItems += 80">Show more files</button>
      <template v-if="confirmation.action === 'trash'">
        <p>
          Move these files to {{ binName }}.
          {{ confirmation.items.some((item) => item.keeper) ? 'Your verified kept original stays in place. ' : '' }}You can still
          restore them from {{ binName }}. Space comes back only when you empty {{ binName }}. QuireHut never empties it.
        </p>
      </template>
      <template v-else-if="confirmation.action === 'discard'">
        <p class="note warn">
          This permanently deletes the listed cache items. You cannot undo this.
          {{
            discardNeedsWord
              ? 'Some files cannot be recreated. You may lose unsaved work, diagnostic records or downloads needed offline.'
              : 'These files rebuild themselves when the app or browser runs again.'
          }}
        </p>
        <label v-if="discardNeedsWord" class="field">
          <span class="label">Type DELETE to confirm</span>
          <input v-model="word" class="input" type="text" autocomplete="off" spellcheck="false" data-testid="sc-discard-word" />
        </label>
      </template>
      <template v-else>
        <p v-if="confirmation.action === 'move'">
          Move these files out of their current folders. Recovery keeps them and a local record of their locations on the same
          drive. This does not free space.
          <template v-if="releasing">
            {{ plural(releasing, 'item') }} here will be deleted for good after {{ settings.careAutoReleaseDays }} days, because
            automatic release is on.
          </template>
        </p>
        <p v-else-if="restoringAll">
          Restore only the listed files, newest group first. Existing names stay in place. Downloads moves have their own undo.
        </p>
        <p v-else-if="restoringOne">Restore this file to its original folder. If its name is in use, it will stay in Recovery.</p>
        <p v-else>Restore the entire batch to its original folders. If a name is in use, that file will stay in Recovery.</p>
        <label v-if="needsClosed" class="row">
          <input type="checkbox" v-model="closed" data-testid="sc-clean-closed" />
          <span>I’ve closed the apps and background tools using these caches.</span>
        </label>
      </template>
      <div class="actions">
        <button type="button" class="btn" data-testid="sc-clean-cancel" @click="closeDialog">Cancel</button>
        <button
          type="button"
          class="btn"
          :class="confirmation.action === 'discard' ? 'danger' : 'primary'"
          data-testid="sc-clean-confirm"
          :disabled="!ready"
          @click="confirm"
        >
          {{ restoringAll ? 'Restore all verified files' : restoringOne ? 'Restore file' : buttons[confirmation.action] }}
        </button>
      </div>
    </ModalDialog>
  </div>
  <details v-if="!browser && !leftover && screen === 'protected'" class="coverage">
    <summary>What gets checked?</summary>
    <div class="care-grid hint">
      <p>
        <strong>Caches</strong> · Supported package downloads and thumbnails at least 30 days old. Apps may have to download them
        again.
      </p>
      <p>
        <strong>Copies</strong> · Pick 2 to 128 local files up to 16 GB each. Compare up to 64 GB of data. Only byte-for-byte
        matches can move. One copy always stays in place.
      </p>
      <p>
        <strong>Recovery</strong> · Moves stay on this drive for undo and use the same space. App leftovers and copies are
        protected from permanent deletion.
      </p>
    </div>
  </details>
</template>

<style scoped>
.task-size {
  padding: 6px 12px;
  color: var(--tint-ink);
  background: var(--tint);
  border-radius: var(--r);
  font-size: 13px;
  font-variant-numeric: tabular-nums;
}
.scan-summary {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(224px, 100%), 1fr));
  gap: 10px;
}
.scan-summary button {
  display: flex;
  align-items: center;
  text-align: left;
  gap: 8px;
  padding: 14px;
  border: 1px solid var(--line);
  border-radius: var(--r-l);
  background: var(--panel);
  box-shadow: var(--shadow-1);
  font-size: 13px;
}
.scan-summary button:hover {
  border-color: var(--action);
}
.scan-summary strong {
  margin-left: auto;
  font: 500 22px var(--display);
}
.scan-summary small {
  color: var(--muted);
  font-size: 12px;
}
.symbol {
  display: grid;
  place-items: center;
  flex: none;
  color: var(--action);
  background: var(--tint);
  width: 34px;
  height: 34px;
  border-radius: var(--r);
}

.selection-bar {
  position: sticky;
  bottom: 0;
  background: var(--panel);
  padding: 10px 0 6px;
  border-top: 1px solid var(--line);
  z-index: 1;
}
.categories {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(256px, 100%), 1fr));
  gap: 8px;
  max-height: 264px;
  overflow: auto;
  padding: 3px;
}
.impact {
  display: grid;
  gap: 8px;
  padding: 10px 12px;
  background: var(--tint);
  color: var(--tint-ink);
  border-radius: var(--r);
}
.impact .select {
  width: auto;
  max-width: 100%;
}
.source {
  position: relative;
  display: grid;
}
.protect {
  position: absolute;
  top: 3px;
  right: 4px;
  padding: 4px 8px;
  color: var(--action);
}
.protect[aria-pressed='true'] {
  background: var(--tint);
}
.source.protected .group {
  opacity: 1;
}
.group .row {
  padding-right: 34px;
}
.group {
  min-width: 0;
  overflow-wrap: anywhere;
  display: grid;
  gap: 6px;
  border-radius: var(--r);
  border: 1px solid var(--line);
  padding: 10px;
  text-align: left;
  background: var(--canvas);
}
.group:enabled:hover,
.group[aria-pressed='true'] {
  border-color: var(--action);
  background: var(--tint);
}
.group .row {
  color: var(--action);
  font-weight: 500;
  gap: 8px;
}
.share {
  height: 5px;
  border-radius: 8px;
  background: var(--line);
  overflow: hidden;
}
.share i {
  display: block;
  height: 100%;
  border-radius: 8px;
  background: var(--action);
}

.progress {
  margin: 5px 0;
}
details[open] summary {
  margin-bottom: 8px;
}
.coverage {
  padding: 0 4px;
}
.item {
  display: grid;
  gap: 3px;
  overflow-wrap: anywhere;
}
.batch {
  display: flex;
  align-items: start;
  gap: 10px;
  flex-wrap: wrap;
  border-top: 1px solid var(--line);
  padding-top: 10px;
}
.batch details {
  flex-basis: 240px;
}
summary {
  color: var(--action);
  cursor: pointer;
}
.care-list {
  max-height: min(32vh, 300px);
  padding: 4px;
  overflow-wrap: anywhere;
}
</style>
