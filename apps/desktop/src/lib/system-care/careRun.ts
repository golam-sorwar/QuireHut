import { computed, onBeforeUnmount, ref, shallowRef, watch } from 'vue';
import type { CarePlan } from '@/bindings/CarePlan';
import type { CareItem } from '@/bindings/CareItem';
import type { CareResult } from '@/bindings/CareResult';
import type { SystemCareContext, SystemCareRequest } from './contract';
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
  type CacheKind,
  type Observations,
} from './check';
import { freshness } from './maintenance/model';

type Stage = 'welcome' | 'checking' | 'stopped' | 'results' | 'review' | 'confirm' | 'moving' | 'finished' | 'expired';
interface Part {
  kind: CacheKind;
  batch: string;
  items: CareItem[];
  report?: CareResult;
  pending: 'move' | 'restore' | 'discard' | null;
  moved: CareItem[];
  failed: CareItem[];
  skipped: CareItem[];
  restored: CareItem[];
  discarded: CareItem[];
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
  const selection = computed(() => rows.value.filter((row) => row.allowed && keys.value.includes(row.item.id)));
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
      if (value && stage.value === 'moving' && selection.value.some((row) => row.item.id === value.item))
        progress.value.set(value.item, value.status);
    },
    { flush: 'sync' },
  );
  const pending = computed(() => parts.value.some((p) => p.pending !== null));
  const held = computed(() => recoveryTotal(data.value.recovery));
  const message = ref('');
  let version = 0;
  let timeout: ReturnType<typeof setTimeout>;
  let activeIds: string[] = [];
  let opened = true;
  const dismiss = (plan?: CarePlan | null) => {
    if (plan?.plan && plan.items.length) void call('careDismiss', { plan: plan.plan }).catch(() => {});
  };
  function release() {
    version++;
    clearTimeout(timeout);
    for (const id of activeIds) void call('cancelSystemCare', { id }).catch(() => {});
    activeIds = [];
    for (const kind of kinds) dismiss(data.value[kind]);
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
    if (expired()) {
      leave('expired');
      return false;
    }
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
      if (shown && ['results', 'review', 'confirm'].includes(stage.value) && expired()) leave('expired');
    },
  );
  watch(
    () => context().revision,
    () => {
      if (!['moving', 'finished', 'welcome'].includes(stage.value)) leave('expired');
    },
  );
  onBeforeUnmount(() => {
    opened = false;
    if (!pending.value) release();
  });
  async function start() {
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
    timeout = setTimeout(() => leave('expired'), freshness);
    async function observe<K extends keyof Observations>(key: K, task: Promise<Observations[K]>) {
      const value = await task.catch(() => null);
      if (epoch !== version) {
        if (key === 'cleanup' || key === 'privacy') dismiss(value as CarePlan | null);
        return;
      }
      data.value = { ...data.value, [key]: value ?? null };
    }
    await Promise.all([
      observe('cleanup', call('careCaches', { id: id(), browser: false })),
      observe('privacy', call('careCaches', { id: id(), browser: true })),
      observe('apps', call('careApps')),
      observe('performance', call('careActivity')),
      observe('storage', call('careVitals')),
      observe('maintenance', call('careMonitor')),
      observe('recovery', call('careRecovery')),
    ]);
    if (epoch !== version) return;
    activeIds = [];
    if (expired()) return leave('expired');
    stage.value = 'results';
    const result = data.value;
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
  async function apply() {
    if (stage.value !== 'confirm' || !confirmed.value || !valid() || !selection.value.length) return;
    parts.value = kinds.flatMap((kind) => {
      const items = selection.value.filter((r) => r.kind === kind).map((r) => r.item);
      return items.length
        ? [{ kind, items, batch: '', pending: 'move' as const, moved: [], skipped: [], failed: [], restored: [], discarded: [] }]
        : [];
    });
    clearTimeout(timeout);
    progress.value.clear();
    stage.value = 'moving';
    for (const part of parts.value) {
      const plan = data.value[part.kind];
      try {
        if (
          !opened ||
          !plan ||
          expired() ||
          !context().visible ||
          part.items.some((i) => protectedSource(i.source, settings.careIgnored))
        ) {
          dismiss(plan);
          part.skipped = part.items;
          continue;
        }

        const response = await call('careApply', { plan: plan.plan, items: part.items.map((i) => i.id) });
        const { done, skipped, failed } = summarise(response, part.items, 'moved');
        part.moved = done;
        part.failed = failed;
        part.skipped = skipped;
        part.batch = response.batch;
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
  async function finish(index: number, action: 'restore' | 'discard', word: string) {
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
    if (action === 'discard' && (word !== 'DELETE' || items.some((i) => protectedSource(i.source, settings.careIgnored)))) return;
    const args = { batch: part.batch, items: items.map((item) => item.id) };
    part.pending = action;
    message.value = '';
    try {
      const response =
        action === 'discard' ? await call('careDiscardCache', { ...args, confirmation: word }) : await call('careRestore', args);
      const { done, skipped, failed } = summarise(response, items, action === 'discard' ? 'discarded' : 'restored');
      if (action === 'discard') part.discarded.push(...done);
      else part.restored.push(...done);
      part.skipped.push(...skipped);
      part.failed.push(...failed);
      part.report = response;
    } catch {
      part.failed.push(...items);
    } finally {
      part.moved = [];
      part.pending = null;
      if (part.failed.length || part.skipped.length)
        message.value = 'Some changes could not be verified. Open Recovery to check what remains.';
      request({ type: 'refresh' });
    }
  }
  return {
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
    finish,
  };
}
