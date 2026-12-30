import { computed, onBeforeUnmount, ref, shallowRef, watch } from 'vue';
import type { CarePlan } from '@/bindings/CarePlan';
import type { CareItem } from '@/bindings/CareItem';
import type { CareResult } from '@/bindings/CareResult';
import type { Section, SystemCareContext, SystemCareRequest } from './contract';
import { call } from '@/lib/bridge';
import { careProgress, saveSettings, savingSettings, settings } from '@/lib/store';
import {
  cacheTotal,
  eligibleRows,
  findings,
  kinds,
  protectedSource,
  recoveryTotal,
  summarise,
  total,
  verdict,
  type PlanKind,
  type Observations,
} from './check';
import { needsTypedDelete } from './cleanup/impact';
import { useIdle } from './cleanup/idle';
import { freshness } from './maintenance/model';

type Stage = 'welcome' | 'checking' | 'stopped' | 'results' | 'review' | 'confirm' | 'moving' | 'finished' | 'expired';
interface Part {
  kind: PlanKind;
  batch: string;
  items: CareItem[];
  report?: CareResult;
  pending: 'move' | 'restore' | 'discard' | 'trash' | null;
  moved: CareItem[];
  failed: CareItem[];
  skipped: CareItem[];
  restored: CareItem[];
  discarded: CareItem[];
  trashed: CareItem[];
}
export function useCareRun(context: () => SystemCareContext, request: (event: SystemCareRequest) => void) {
  const stage = ref<Stage>('welcome');
  const checked = ref(0);
  const data = shallowRef<Observations>({});
  const checkedRecents = ref<boolean>();
  const keys = ref<string[]>([]);
  const confirmed = ref(false);
  const cards = computed(() => findings(data.value, settings.careIgnored, checkedRecents.value));
  const summary = computed(() => verdict(cards.value));
  const rows = computed(() => eligibleRows(data.value, settings.careIgnored));
  const chosen = computed(() => new Set(keys.value));
  const selection = computed(() => rows.value.filter((row) => row.allowed && chosen.value.has(row.item.id)));
  /** An open program such as Node is asked about on its own, so nothing has to be closed for it. */
  const needsClosed = computed(() => selection.value.some((row) => !row.item.open));
  const idle = useIdle();
  const amount = computed(() => total(selection.value.map((r) => r.item)));
  const finished = computed(() =>
    cards.value
      .filter((c) => data.value[c.id] !== undefined && (c.id !== 'cleanup' || data.value.recovery !== undefined))
      .map((c) => c.id),
  );
  const parts = ref<Part[]>([]);
  const progress = ref(new Map<string, string>());
  watch(
    () => careProgress.value,
    (value) => {
      if (value && stage.value === 'moving' && chosen.value.has(value.item)) progress.value.set(value.item, value.status);
    },
    { flush: 'sync' },
  );
  const pending = computed(() => parts.value.some((p) => p.pending !== null));
  const held = computed(() => recoveryTotal(data.value.recovery));
  const message = ref('');
  let version = 0;
  let timeout: ReturnType<typeof setTimeout>;
  const aged = ref(false);
  let activeIds: string[] = [];
  let opened = true;
  const added = { copies: 0, project: 0 };
  let loginNames: Set<string> | undefined;
  const newLogins = ref<number | null>(null);
  const dismiss = (plan?: CarePlan | null) => {
    if (plan?.plan && plan.items.length) void call('careDismiss', { plan: plan.plan }).catch(() => {});
  };
  function release() {
    version++;
    clearTimeout(timeout);
    for (const id of activeIds) void call('cancelSystemCare', { id }).catch(() => {});
    activeIds = [];
    for (const kind of kinds) dismiss(data.value[kind]);
    aged.value = false;
    data.value = {};
    keys.value = [];
    confirmed.value = false;
  }
  function leave(next: Stage = 'welcome') {
    if (pending.value || stage.value === 'moving') return;
    release();
    parts.value = [];
    message.value = '';
    stage.value = next;
    request({ type: 'checked' });
  }
  function expired() {
    return Date.now() < checked.value || Date.now() - checked.value >= freshness;
  }
  function valid() {
    if (expired()) aged.value = true;
    return context().visible && !context().busy && !savingSettings.value;
  }
  function review() {
    if (!valid() || !['results', 'review'].includes(stage.value) || !selection.value.length) return;
    confirmed.value = false;
    stage.value = 'confirm';
  }
  watch(
    () => settings.careIgnored.slice(),
    () => {
      keys.value = selection.value.map((r) => r.item.id);
      if (stage.value === 'confirm') {
        confirmed.value = false;
        stage.value = 'review';
      }
    },
  );
  watch(
    () => context().visible,
    (shown) => {
      if (!shown && stage.value === 'checking') leave('stopped');
      if (!shown && stage.value === 'confirm') {
        confirmed.value = false;
        stage.value = 'results';
      }
      if (shown && ['results', 'review', 'confirm'].includes(stage.value) && expired()) aged.value = true;
    },
  );
  // A grant can expand the next check, never an existing preview. A
  // withdrawal also invalidates replies that are still in flight.
  watch(
    [() => settings.careFolderChoice, () => settings.careProtectedChoice],
    (next, previous) => {
      if (!previous.some((value, i) => value === true && next[i] !== true)) return;
      loginNames = undefined;
      newLogins.value = null;
      if (!pending.value && stage.value !== 'moving') leave(stage.value === 'welcome' ? 'welcome' : 'stopped');
      else data.value = { ...data.value, apps: undefined };
    },
    { flush: 'sync' },
  );
  // Folder observations are independent of reviewed cache identities.
  watch(
    () => context().revision,
    () => {
      if (stage.value === 'confirm') {
        confirmed.value = false;
        stage.value = 'review';
      }
    },
  );
  onBeforeUnmount(() => {
    opened = false;
    idle.answer(false);
    if (!pending.value) release();
  });
  async function start(priority?: Section) {
    if (!context().visible || context().busy || pending.value || stage.value === 'checking' || stage.value === 'moving') return;
    leave();
    stage.value = 'checking';
    const epoch = version;
    const id = () => {
      const token = crypto.randomUUID();
      activeIds.push(token);
      return token;
    };
    checked.value = Date.now();
    checkedRecents.value = context().snapshot?.keepRecents;
    timeout = setTimeout(() => {
      aged.value = true;
      if (stage.value === 'confirm') {
        confirmed.value = false;
        stage.value = 'review';
      }
    }, freshness);
    async function observe<K extends keyof Observations>(key: K, task: Promise<Observations[K]>) {
      const value = await task.catch(() => null);
      if (epoch !== version) {
        if (key === 'cleanup' || key === 'privacy' || key === 'folders') dismiss(value as CarePlan | null);
        return;
      }
      data.value = { ...data.value, [key]: value ?? null };
    }
    const operations = {
      cleanup: () => observe('cleanup', call('careCaches', { id: id(), browser: false })),
      privacy: () => observe('privacy', call('careCaches', { id: id(), browser: true })),
      folders: () => observe('folders', call('careFolders', { id: id() })),
      apps: () => observe('apps', call('careApps')),
      performance: () => observe('performance', call('careActivity')),
      storage: () => observe('storage', call('careVitals')),
      maintenance: () => observe('maintenance', call('careMonitor')),
      recovery: () => observe('recovery', call('careRecovery')),
    };
    const sequence = Object.keys(operations) as (keyof typeof operations)[];
    await Promise.all(sequence.sort((a, b) => Number(b === priority) - Number(a === priority)).map((k) => operations[k]()));
    if (epoch !== version) return;
    activeIds = [];
    if (expired()) return leave('expired');
    stage.value = 'results';
    const result = data.value;
    const startup = result.apps?.sources.filter((s) => s.kind === 'startup') ?? [];
    newLogins.value = null;
    if (
      startup.some((s) => s.state === 'checked') &&
      startup.every((s) => !s.skipped && s.state !== 'unavailable' && s.state !== 'limited')
    ) {
      const now = new Set(startup.flatMap((s) => s.entries.map((e) => e.token)));
      if (loginNames) newLogins.value = [...now].filter((t) => !loginNames!.has(t)).length;
      loginNames = now;
    }
    keys.value = rows.value
      .filter((r) => r.kind === 'cleanup' && r.safety === 'Rebuilds itself' && !r.item.open)
      .map((r) => r.item.id);
    request({
      type: 'checked',
      ...(result.apps ? { apps: result.apps } : {}),
      ...(result.performance ? { activity: result.performance } : {}),
    });
    if (settings.keepCareTotals && !savingSettings.value) {
      const reading = {
        at: checked.value,
        caches: cacheTotal(result.cleanup),
        browser: cacheTotal(result.privacy),
        held: held.value,
      };
      await saveSettings({ careTotals: [reading, ...settings.careTotals].slice(0, 24) });
      if (version === epoch && settings.careTotals[0]?.at !== reading.at) message.value = 'Could not save this reading.';
    }
  }
  let halted = false;
  async function apply() {
    if (stage.value !== 'confirm' || (needsClosed.value && !confirmed.value) || !valid() || !selection.value.length) return;
    parts.value = kinds.flatMap((kind) => {
      const items = selection.value.filter((r) => r.kind === kind).map((r) => r.item);
      return items.length
        ? [
            {
              kind,
              items,
              batch: '',
              pending: 'move' as const,
              moved: [],
              skipped: [],
              failed: [],
              restored: [],
              discarded: [],
              trashed: [],
            },
          ]
        : [];
    });
    clearTimeout(timeout);
    progress.value.clear();
    stage.value = 'moving';
    halted = false;
    for (const part of parts.value) {
      const plan = data.value[part.kind];
      try {
        if (
          halted ||
          !opened ||
          !plan ||
          ((part.kind === 'copies' || part.kind === 'project') &&
            (Date.now() < added[part.kind] || Date.now() - added[part.kind] >= freshness)) ||
          !context().visible ||
          part.items.some((i) => protectedSource(i.source, settings.careIgnored))
        ) {
          dismiss(plan);
          part.skipped = part.items;
          continue;
        }

        const response = await idle.run(part.items, (items) =>
          call('careApply', { plan: plan.plan, items: items.map((i) => i.id) }),
        );
        if (!response.batch) dismiss(plan);
        const { done, skipped, failed } = summarise(response, part.items, 'moved');
        part.moved = done;
        part.failed = failed;
        part.skipped = skipped;
        part.batch = response.batch;
        part.report = response;
      } catch {
        part.failed = part.items;
      } finally {
        data.value = { ...data.value, [part.kind]: plan ? { ...plan, plan: '' } : null };
        part.pending = null;
      }
    }
    release();
    stage.value = 'finished';
    request({ type: 'checked' });
    request({ type: 'refresh' });
  }
  /** What already moved stays in Recovery. Everything else stays in place. */
  function stopMoves() {
    if (stage.value !== 'moving') return;
    halted = true;
    idle.answer(false);
    void call('cancelSystemCare', { id: 'care-moves' }).catch(() => {});
  }
  async function finish(index: number, action: 'restore' | 'discard' | 'trash', word: string, refreshAfter = true) {
    const part = parts.value[index];
    if (
      !part?.moved.length ||
      !part.batch ||
      pending.value ||
      stage.value !== 'finished' ||
      !context().visible ||
      context().busy ||
      savingSettings.value
    )
      return;
    const items = part.moved;
    const validWord = needsTypedDelete(items) ? word === 'DELETE' : word === 'CONFIRM' || word === 'DELETE';
    if (
      action === 'discard' &&
      ((part.kind !== 'cleanup' && part.kind !== 'privacy') ||
        !validWord ||
        items.some((i) => protectedSource(i.source, settings.careIgnored)))
    )
      return;
    if (
      action === 'trash' &&
      (!['copies', 'leftovers', 'project', 'folders'].includes(part.kind) ||
        items.some((i) => protectedSource(i.source, settings.careIgnored)))
    )
      return;
    const { batch } = part;
    let left: CareItem[] = [];
    part.pending = action;
    message.value = '';
    try {
      const response = await idle.run(items, (some) => {
        const args = { batch, items: some.map((item) => item.id) };
        return action === 'discard'
          ? call('careDiscardCache', { ...args, confirmation: word })
          : action === 'trash'
            ? call('careTrashItems', args)
            : call('careRestore', args);
      });
      const expected = action === 'discard' ? 'discarded' : action === 'trash' ? 'trashed' : 'restored';
      const { done, skipped, failed } = summarise(response, items, expected);
      if (action === 'discard') part.discarded.push(...done);
      else if (action === 'trash') part.trashed.push(...done);
      else part.restored.push(...done);
      // What waits for an open program stays in Recovery and can be freed later.
      const asked = new Set(response.outcomes.filter((o) => o.status === 'ask').map((o) => o.id));
      left = skipped.filter((item) => asked.has(item.id));
      part.skipped.push(...skipped.filter((item) => !asked.has(item.id)));
      part.failed.push(...failed);
      part.report = response;
    } catch {
      part.failed.push(...items);
    } finally {
      part.moved = left;
      part.pending = null;
      if (part.failed.length || part.skipped.length)
        message.value = part.report?.outcomes.some((o) => o.status === 'untrashed')
          ? 'The Trash did not take every item. Those stay in Recovery. Check that Trash is on for this drive, or restore them.'
          : 'Some changes could not be verified. Open Recovery to check what remains.';
      if (refreshAfter) request({ type: 'refresh' });
    }
  }
  async function restoreAll() {
    if (pending.value || stage.value !== 'finished' || !context().visible || context().busy || savingSettings.value) return;
    for (let i = 0; i < parts.value.length; i++) if (parts.value[i]?.moved.length) await finish(i, 'restore', '', false);
    request({ type: 'refresh' });
  }
  function add(kind: 'copies' | 'leftovers' | 'project', plan: CarePlan, ids: string[]) {
    if (
      !context().visible ||
      !plan.plan ||
      pending.value ||
      !['results', 'welcome', 'review', 'stopped', 'finished'].includes(stage.value) ||
      data.value[kind] ||
      !ids.length
    )
      return false;
    const allowed = new Set(
      eligibleRows({ [kind]: plan }, settings.careIgnored)
        .filter((r) => r.allowed)
        .map((r) => r.item.id),
    );
    const existing = new Set(rows.value.map((r) => r.item.id));
    const requested = new Set(ids);
    if (requested.size !== ids.length || ids.some((id) => !allowed.has(id) || existing.has(id))) return false;
    const entries = plan.items.filter((i) => requested.has(i.id));
    if (entries.length !== ids.length) return false;
    if (kind === 'copies' || kind === 'project') added[kind] = Date.now();
    if (!checked.value || ['welcome', 'stopped', 'finished'].includes(stage.value)) checked.value = Date.now();
    data.value = { ...data.value, [kind]: { ...plan, items: entries } };
    keys.value = [...new Set([...keys.value, ...ids])];
    stage.value = 'review';
    return true;
  }
  return {
    add,
    aged,
    restoreAll,
    newLogins,
    stage,
    progress,
    checked,
    data,
    keys,
    confirmed,
    cards,
    summary,
    rows,
    selection,
    needsClosed,
    idle,
    amount,
    finished,
    parts,
    pending,
    held,
    message,
    leave,
    review,
    start,
    apply,
    stopMoves,
    finish,
  };
}
