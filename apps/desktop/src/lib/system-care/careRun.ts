import { computed, onBeforeUnmount, ref, shallowRef, watch } from 'vue';
import type { CarePlan } from '@/bindings/CarePlan';
import type { CareItem } from '@/bindings/CareItem';
import type { CareRecovery } from '@/bindings/CareRecovery';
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
  verdict,
  type PlanKind,
  type Observations,
} from './check';
import { appsToClose, needsStatement, needsTypedDelete, onlyTrash } from './cleanup/impact';
import type { Left, Measured } from './receipt';
import { useIdle } from './cleanup/idle';
import { freshness } from './maintenance/model';
import { useWaiting } from './review';

type Stage = 'welcome' | 'checking' | 'stopped' | 'results' | 'review' | 'moving' | 'finished';
/** Scans that the broker can cancel. They read many files, so they wait while QuireHut is busy. */
const scans = ['cleanup', 'privacy', 'folders'] as const;
type Scan = (typeof scans)[number];
interface Part {
  kind: PlanKind;
  batch: string;
  items: CareItem[];
  pending: 'move' | 'restore' | 'discard' | 'trash' | null;
  moved: CareItem[];
  failed: CareItem[];
  skipped: CareItem[];
  restored: CareItem[];
  discarded: CareItem[];
  trashed: CareItem[];
  /** Why an item was not changed, by its identifier. */
  left: Map<string, Left>;
  /** Recovery can withdraw permission to delete without withdrawing Undo. */
  restoreOnly: Set<string>;
  /** When the automatic release may delete what rebuilds itself. Decided at the move, not by the setting of today. */
  expires?: number;
  /** Moved by this run, and then put back, deleted or sent to the Trash somewhere else, such as in Recovery. */
  gone: CareItem[];
}

/** After a lost move reply only the original, one-use item IDs can identify its receipt. */
function reconcile(part: Part, now: CareRecovery, revisit = false) {
  const ids = new Set(part.items.map((item) => item.id));
  const match = part.batch || now.batches.find((b) => b.items.some((item) => ids.has(item.id)))?.batch;
  const matches = now.batches.filter((b) => b.batch === match || (!part.batch && b.items.some((item) => ids.has(item.id))));
  const batch = matches.length === 1 ? matches[0] : undefined;
  const cache = part.kind === 'cleanup' || part.kind === 'privacy';
  const valid = batch?.batch && batch.cache === cache && batch.items.every((item) => ids.has(item.id));
  const rows = new Map<string, CareItem | null>();
  if (batch && valid) {
    for (const item of batch.items) rows.set(item.id, rows.has(item.id) ? null : item);
  }
  const held = new Set(part.moved.map((item) => item.id));
  const uncertain = new Set(part.failed.map((item) => item.id));
  const skipped = new Set(part.skipped.map((item) => item.id));
  for (const item of part.items) {
    const { id } = item;
    if (!uncertain.has(id) && !held.has(id) && !(part.batch && skipped.has(id))) continue;
    const row = rows.get(id);
    if (
      batch &&
      row &&
      row.name === item.name &&
      row.bytes === item.bytes &&
      row.source === item.source &&
      row.modified === item.modified &&
      row.keeper === item.keeper
    ) {
      part.batch = batch.batch;
      part.expires = batch.expires;
      if (row.discardable && (row.typed === false || item.decision?.typed)) part.restoreOnly.delete(id);
      else part.restoreOnly.add(id);
      held.add(id);
      uncertain.delete(id);
      skipped.delete(id);
      if (part.left.get(id)?.action === 'move') part.left.delete(id);
    } else if ((revisit || held.has(id)) && !skipped.has(id)) {
      held.delete(id);
      // Missing from an incomplete reading is not evidence that a held file left Recovery.
      if (!now.unavailable && (!matches.length || valid) && !rows.has(id) && part.left.get(id)?.action !== 'move') {
        part.gone.push(item);
        uncertain.delete(id);
        part.left.delete(id);
      } else uncertain.add(id);
    }
  }
  // Keep the original receipt order, including anything excluded from the attempted change.
  part.moved = part.items.filter((item) => held.has(item.id));
  part.failed = part.items.filter((item) => uncertain.has(item.id));
  part.skipped = part.items.filter((item) => skipped.has(item.id));
}

export function useCareRun(context: () => SystemCareContext, request: (event: SystemCareRequest) => void) {
  const stage = ref<Stage>('welcome');
  const checked = ref(0);
  const data = shallowRef<Observations>({});
  const checkedRecents = ref<boolean>();
  const keys = ref<string[]>([]);
  const confirmed = ref(false);
  // Empty plans still affect coverage, but need no new rows from the other plans.
  const plans = computed<Observations>((previous) => {
    const current = data.value;
    const populated = (kind: PlanKind) => (current[kind]?.items.length ? current[kind] : undefined);
    if (previous && kinds.every((kind) => previous[kind] === populated(kind))) return previous;
    return Object.fromEntries(kinds.map((kind) => [kind, populated(kind)]));
  });
  const rows = computed(() => eligibleRows(plans.value, settings.careIgnored));
  const cards = computed(() => findings(data.value, settings.careIgnored, checkedRecents.value, rows.value));
  const summary = computed(() => verdict(cards.value));
  const reviewScope = ref<string[] | null>(null);
  const reviewed = computed(() => {
    if (!reviewScope.value) return rows.value;
    const ids = new Set(reviewScope.value);
    return rows.value.filter(({ item }) => ids.has(item.id));
  });
  const chosen = computed(() => new Set(keys.value));
  const selection = computed(() => {
    const scope = reviewed.value;
    const ids = chosen.value;
    return ids.size ? scope.filter((row) => row.allowed && ids.has(row.item.id)) : [];
  });
  /** Only the person can say that these are closed. The broker refuses or asks about the others itself. */
  const toClose = computed(() => appsToClose(selection.value));
  const needsClosed = computed(() => toClose.value.length > 0);
  const idle = useIdle();
  const amount = computed(() => selection.value.reduce((sum, row) => sum + row.item.bytes, 0));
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
  /** Free space around the last change, as the broker read it. Never a sum of file sizes. */
  const space = shallowRef<Measured>();
  /** The check chose nothing, although it found files. */
  const unsuggested = ref(false);
  const waiting = ref(false);
  const retrying = ref<Scan>();
  /** The scan that starts last, so it is the one that waits while other rooms read. */
  const lastScan = ref('');
  const inLine = useWaiting(lastScan);
  let resume: (() => void) | undefined;
  let interruptions = 0;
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
  function cancelScans() {
    for (const id of activeIds) void call('cancelSystemCare', { id }).catch(() => {});
    activeIds = [];
  }
  function release() {
    version++;
    clearTimeout(timeout);
    cancelScans();
    resume?.();
    resume = undefined;
    for (const kind of kinds) dismiss(data.value[kind]);
    reviewScope.value = null;
    retrying.value = undefined;
    aged.value = false;
    data.value = {};
    keys.value = [];
    confirmed.value = false;
    unsuggested.value = false;
  }
  function leave(next: Stage = 'welcome') {
    if (pending.value || stage.value === 'moving') return;
    release();
    parts.value = [];
    message.value = '';
    space.value = undefined;
    stage.value = next;
    request({ type: 'checked' });
  }
  function expired() {
    return Date.now() < checked.value || Date.now() - checked.value >= freshness;
  }
  let stated = 0;
  watch(confirmed, () => (stated = Date.now()), { flush: 'sync' });
  /** A reading and a statement about closed apps both grow old. */
  function age() {
    if (expired()) aged.value = true;
    if (confirmed.value && Date.now() - stated >= freshness) confirmed.value = false;
  }
  function valid() {
    age();
    return context().visible && !context().busy && !savingSettings.value;
  }
  function review() {
    if (stage.value === 'results') stage.value = 'review';
  }
  watch(
    () => settings.careIgnored.slice(),
    () => {
      keys.value = rows.value.filter((r) => r.allowed && chosen.value.has(r.item.id)).map((r) => r.item.id);
      confirmed.value = false;
    },
  );
  // The statement covers the files that were selected when it was made.
  watch(
    () => new Set(selection.value.filter(needsStatement).map((row) => row.item.id)),
    (next, previous) => {
      if ([...next].some((id) => !previous.has(id))) confirmed.value = false;
    },
    { flush: 'sync' },
  );
  watch(
    () => context().visible,
    (shown) => {
      if (shown && ['results', 'review'].includes(stage.value)) age();
    },
  );
  /** Something more urgent runs. What was read stays, and the missing scans start again afterwards. */
  function hold(on: boolean) {
    if (waiting.value === on) return;
    waiting.value = on;
    if (on) {
      interruptions++;
      cancelScans();
    } else {
      resume?.();
      resume = undefined;
    }
  }
  // A grant can expand the next check, never an existing preview. A
  // withdrawal also invalidates replies that are still in flight.
  watch(
    [() => settings.careFolderChoice, () => settings.careProtectedChoice],
    (next, previous) => {
      if (!previous.some((value, i) => value === true && next[i] !== true)) return;
      loginNames = undefined;
      newLogins.value = null;
      if (stage.value === 'moving') stopMoves('access');
      if (stage.value === 'finished') return;
      if (!pending.value && stage.value !== 'moving') {
        // The broker revoked every move token. Independent readings need no new permission.
        const { storage, performance, maintenance, recovery } = data.value;
        const started = stage.value !== 'welcome';
        leave();
        if (started) {
          data.value = { storage, performance, maintenance, recovery };
          stage.value = 'results';
        }
      } else data.value = { ...data.value, apps: undefined };
    },
    { flush: 'sync' },
  );
  // Another folder is another scope. A new reading of the same one changes nothing here.
  watch(
    () => context().folder?.grant,
    () => (confirmed.value = false),
  );
  onBeforeUnmount(() => {
    opened = false;
    idle.answer(false);
    if (!pending.value) release();
  });
  function stopCheck() {
    if (!retrying.value) return leave('stopped');
    version++;
    cancelScans();
    resume?.();
    resume = undefined;
    retrying.value = undefined;
    stage.value = 'results';
    message.value = 'Recheck stopped. Your earlier results are unchanged.';
  }
  async function start(priority?: Section, retry?: Scan) {
    if (!context().visible || context().busy || pending.value || stage.value === 'checking' || stage.value === 'moving') return;
    if (retry) {
      if (stage.value !== 'review' && stage.value !== 'results') return;
      retrying.value = retry;
      message.value = '';
    } else leave();
    stage.value = 'checking';
    const epoch = version;
    const id = () => {
      const token = crypto.randomUUID();
      activeIds.push(token);
      return token;
    };
    if (!retry) {
      checked.value = Date.now();
      checkedRecents.value = context().snapshot?.keepRecents;
      timeout = setTimeout(age, freshness);
    }
    let completed = false;
    async function observe<K extends keyof Observations>(key: K, task: Promise<Observations[K]>) {
      const turn = interruptions;
      const value = await task.catch(() => null);
      if (epoch !== version || (scans.some((scan) => scan === key) && turn !== interruptions)) {
        if (scans.some((scan) => scan === key)) dismiss(value as CarePlan | null);
        return;
      }
      if (retry) {
        completed = true;
        if (!value) {
          message.value = 'Could not recheck. Showing the earlier results.';
          return;
        }
        dismiss(data.value[retry]);
        // New IDs require a fresh choice. Never reselect an item the person unticked.
        keys.value = rows.value.filter((r) => r.kind !== retry && chosen.value.has(r.item.id)).map((r) => r.item.id);
        confirmed.value = false;
        reviewScope.value = null;
        message.value = 'Rechecked this group. Choose any files you want to move from the new results.';
      }
      data.value = { ...data.value, [key]: value ?? null };
    }
    const operations = {
      cleanup: () => observe('cleanup', call('careCaches', { id: id(), browser: false })),
      privacy: () => observe('privacy', call('careCaches', { id: id(), browser: true })),
      folders: async () => {
        const token = (lastScan.value = id());
        await observe('folders', call('careFolders', { id: token }));
        if (lastScan.value === token) lastScan.value = '';
      },
      apps: () => observe('apps', call('careApps')),
      performance: () => observe('performance', call('careActivity')),
      storage: () => observe('storage', call('careVitals')),
      maintenance: () => observe('maintenance', call('careMonitor')),
      recovery: () => observe('recovery', call('careRecovery')),
    };
    const sequence = Object.keys(operations) as (keyof typeof operations)[];
    sequence.sort((a, b) => Number(b === priority) - Number(a === priority));
    let missing = retry ? ([retry] as typeof sequence) : sequence;
    while (missing.length) {
      if (waiting.value) await new Promise<void>((done) => (resume = done));
      if (epoch !== version) return;
      await Promise.all(missing.map((key) => operations[key]()));
      if (epoch !== version) return;
      missing = retry ? (completed ? [] : [retry]) : sequence.filter((key) => data.value[key] === undefined);
    }
    activeIds = [];
    age();
    if (retry) {
      retrying.value = undefined;
      stage.value = 'review';
      unsuggested.value = !selection.value.length && rows.value.some((r) => r.allowed);
      return;
    }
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
    keys.value = rows.value.filter((r) => r.allowed && r.item.decision?.suggested).map((r) => r.item.id);
    unsuggested.value = !keys.value.length && rows.value.some((r) => r.allowed);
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
  /** The person can change held files in Recovery and then come back to this receipt. */
  async function lookAgain() {
    if (stage.value !== 'finished' || pending.value) return;
    if (!parts.value.some((part) => part.moved.length || part.failed.length || (part.batch && part.skipped.length))) return;
    const epoch = ++version;
    const now = await call('careRecovery').catch(() => ({ batches: [], unavailable: 1, released: 0 }));
    if (!now || epoch !== version || stage.value !== 'finished' || pending.value) return;
    for (const part of parts.value) reconcile(part, now, true);
  }
  async function verify(part: Part) {
    sent = '';
    if (!part.failed.length && !(part.pending === 'move' && part.batch && part.skipped.length)) return;
    const now = await call('careRecovery').catch(() => null);
    if (now) reconcile(part, now);
  }
  let halted: 'stopped' | 'access' | undefined;
  /** The plan or batch of the change that was sent last. A Stop names it, so it never reaches another one. */
  let sent = '';
  async function apply() {
    if (stage.value !== 'review' || !valid() || (needsClosed.value && !confirmed.value) || !selection.value.length) return;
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
              left: new Map<string, Left>(),
              restoreOnly: new Set<string>(),
              gone: [],
            },
          ]
        : [];
    });
    clearTimeout(timeout);
    progress.value.clear();
    message.value = '';
    stage.value = 'moving';
    halted = undefined;
    space.value = { action: 'move' };
    const leave = (part: Part, why: Left['why']) => {
      part.skipped = part.items;
      for (const item of part.items) part.left.set(item.id, { action: 'move', why });
    };
    for (const part of parts.value) {
      const plan = data.value[part.kind];
      try {
        const since = part.kind === 'copies' || part.kind === 'project' ? Date.now() - added[part.kind] : 0;
        const old = since < 0 || since >= freshness;
        const kept = part.items.some((i) => protectedSource(i.source, settings.careIgnored));
        const why = halted ?? (!opened ? 'stopped' : old ? 'old' : kept ? 'kept' : undefined);
        if (why || !plan) {
          dismiss(plan);
          leave(part, why ?? 'skipped');
          continue;
        }

        const days = settings.careAutoReleaseDays;
        const response = await idle.run(
          part.items,
          (items) => {
            sent = plan.plan;
            return call('careApply', { plan: plan.plan, items: items.map((i) => i.id) });
          },
          () => !!halted || !opened,
        );
        if (!response.batch) dismiss(plan);
        part.batch = response.batch;
        const { done, skipped, failed } = outcomes(response, part.items, 'moved', part.batch);
        part.moved = done;
        part.failed = failed;
        part.skipped = skipped;
        if (days && done.some((item) => item.releases)) part.expires = Date.now() + days * 86_400_000;
        explain(part, response, 'move', 'moved');
      } catch {
        measure();
        dismiss(plan);
        part.failed = part.items;
        for (const item of part.items) part.left.set(item.id, { action: 'move', why: 'unverified' });
      } finally {
        await verify(part);
        data.value = { ...data.value, [part.kind]: plan ? { ...plan, plan: '' } : null };
        part.pending = null;
      }
    }
    release();
    if (!opened) return;
    stage.value = 'finished';
    request({ type: 'checked' });
    request({ type: 'refresh' });
  }
  /** What already changed stays changed. Everything else stays where it is. */
  function stopMoves(why: 'stopped' | 'access' = 'stopped') {
    if ((stage.value !== 'moving' && !pending.value) || halted) return;
    halted = why;
    // While a question is open, no change runs that could be stopped.
    const asked = !!idle.question.value;
    idle.answer(false);
    if (!asked && sent) void call('cancelSystemCare', { id: 'care-moves', change: sent }).catch(() => {});
  }
  function outcomes(result: CareResult, items: CareItem[], expected: Parameters<typeof summarise>[2], batch: string) {
    // A question or an early stop can have no batch. A completed change must name its own batch.
    const ids = new Set(result.outcomes.map((o) => o.id));
    const wrongBatch = result.batch
      ? result.batch !== batch
      : result.outcomes.some((o) => !['ask', 'stopped'].includes(o.status));
    if (ids.size !== result.outcomes.length || ids.size > items.length || wrongBatch) {
      measure();
      return { done: [], skipped: [], failed: items };
    }
    measure(result);
    return summarise(result, items, expected);
  }
  function explain(part: Part, result: CareResult, action: Left['action'], word: string, items = part.items) {
    const statuses = new Map(result.outcomes.map((o) => [o.id, o.status]));
    const failed = new Set(part.failed);
    for (const item of items) {
      const status = statuses.get(item.id);
      if (failed.has(item)) part.left.set(item.id, { action, why: 'unverified' });
      else if (status && status !== word) {
        part.left.set(item.id, { action, why: status === 'stopped' && halted ? halted : (status as Left['why']) });
      } else part.left.delete(item.id);
    }
  }
  function measure(result?: CareResult) {
    const reading = space.value;
    if (!reading) return;
    // Only the first and last readings bracket the whole operation, even when one is missing.
    const before = 'before' in reading ? reading.before : result?.availableBefore;
    space.value = { action: reading.action, before, after: result?.availableAfter };
  }
  /** `together` continues an undo of every group, which goes on in a hidden tab. */
  async function finish(index: number, action: 'restore' | 'discard' | 'trash', word: string, together = false) {
    const part = parts.value[index];
    if (
      !opened ||
      !part?.moved.length ||
      !part.batch ||
      pending.value ||
      stage.value !== 'finished' ||
      (!together && (!context().visible || context().busy || savingSettings.value))
    )
      return;
    const items = action === 'discard' ? releasable(part) : part.moved;
    if (!items.length) return;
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
      (!onlyTrash.includes(part.kind) || items.some((i) => protectedSource(i.source, settings.careIgnored)))
    )
      return;
    const { batch } = part;
    let left: CareItem[] = [];
    version++;
    part.pending = action;
    message.value = '';
    if (!together) {
      space.value = { action };
      halted = undefined;
    }
    try {
      const change = (some: CareItem[]) => {
        const args = { batch, items: some.map((item) => item.id) };
        sent = batch;
        return action === 'discard'
          ? call('careDiscardCache', { ...args, confirmation: word })
          : action === 'trash'
            ? call('careTrashItems', args)
            : call('careRestore', args);
      };
      const response = await idle.run(items, change, () => !!halted || !opened);
      const expected = action === 'discard' ? 'discarded' : action === 'trash' ? 'trashed' : 'restored';
      const { done, skipped, failed } = outcomes(response, items, expected, batch);
      if (action === 'discard') part.discarded.push(...done);
      else if (action === 'trash') part.trashed.push(...done);
      else part.restored.push(...done);
      // These answers say that the item is still held, so it can be undone or freed later.
      const kept = new Set(
        response.outcomes
          .filter(
            (o) => ['ask', 'in-use', 'untrashed', 'conflict'].includes(o.status) || (!response.batch && o.status === 'stopped'),
          )
          .map((o) => o.id),
      );
      left = skipped.filter((item) => kept.has(item.id));
      part.failed.push(...failed);
      explain(part, response, action, expected, items);
      // A skipped item may be missing, or a check may have refused to change a file that is still held.
      part.failed.push(...skipped.filter((item) => !kept.has(item.id)));
    } catch {
      measure();
      part.failed.push(...items);
      for (const item of items) part.left.set(item.id, { action, why: 'unverified' });
    } finally {
      const attempted = new Set(items.map((i) => i.id));
      // The broker returns each subsequent result in the original receipt order.
      for (const item of left) attempted.delete(item.id);
      part.moved = part.moved.filter((i) => !attempted.has(i.id));
      await verify(part);
      part.pending = null;
      if (!together) request({ type: 'refresh' });
    }
  }
  function releasable(part: Part) {
    return part.moved.filter(
      (i) => i.decision?.discardable && !part.restoreOnly.has(i.id) && !protectedSource(i.source, settings.careIgnored),
    );
  }
  async function restoreAll() {
    if (pending.value || stage.value !== 'finished' || !context().visible || context().busy || savingSettings.value) return;
    space.value = { action: 'restore' };
    halted = undefined;
    for (let i = 0; i < parts.value.length && !halted; i++)
      if (parts.value[i]?.moved.length) await finish(i, 'restore', '', true);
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
    reviewScope.value = null;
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
    reviewed,
    reviewScope,
    retrying,
    stopCheck,
    releasable,
    selection,
    toClose,
    needsClosed,
    space,
    unsuggested,
    waiting,
    inLine,
    hold,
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
    lookAgain,
  };
}
