import {
  computed,
  onBeforeUnmount,
  provide,
  reactive,
  ref,
  shallowRef,
  watch,
  type ComputedRef,
  type InjectionKey,
  type Ref,
} from 'vue';
import { call } from '@/lib/bridge';
import type { CareFolder } from '@/bindings/CareFolder';
import { working, tabs, isRunning, hasUnsaved, settings, savingSettings } from '@/lib/store';
import type { CareScanProgress } from '@/bindings/CareScanProgress';
import type { SystemCareContext, SystemCareSnapshot } from './contract';
import type { Scope } from './privacy/permissions';

type Location = NonNullable<SystemCareContext['folder']>;
export const reviewAccess: InjectionKey<(scope?: Scope) => void> = Symbol('reviewAccess');
export const initialAccess: InjectionKey<() => Scope> = Symbol('initialAccess');
export const folderControls: InjectionKey<{
  readonly drive: CareFolder | null;
  readonly mappedAt: number;
  /** The map comes from an earlier visit. */
  readonly fromSaved?: boolean;
  readonly personal: boolean;
  readonly libraries?: boolean;
  readonly mapping: boolean;
  /** The map was asked for and starts by itself when the current job ends. */
  readonly queued?: boolean;
  readonly mapIssue: string;
  mapDrive(personal?: boolean, libraries?: boolean): Promise<void>;
  stopMap(): void;
  readonly trail: readonly string[];
  readonly progress: CareScanProgress | null;
  readonly protected: boolean;
  readonly protecting: boolean;
  readonly root: string;
  pause(): void;
  enter(token: string): void;
  back(index: number): void;
  protect(): void;
}> = Symbol('Storage navigation');

/** Whether a reading waits until others have finished. It goes on by itself, so this is asked only until then. */
export function useWaiting(id: Ref<string>) {
  const waiting = ref(false);
  watch(id, (current, _, invalidate) => {
    waiting.value = false;
    if (!current) return;
    let active = true;
    let timer = setTimeout(ask, 400);
    async function ask() {
      const reading = await call('careScanProgress', { id: current }).catch(() => null);
      if (!active) return;
      waiting.value = reading?.waiting === true;
      if (waiting.value) timer = setTimeout(ask, 500);
    }
    invalidate(() => {
      active = false;
      clearTimeout(timer);
    });
  });
  return waiting;
}

/** One observation per refresh. A hidden tab finishes what was asked for and never starts a scan on its own. */
export function useCareReview(tabId: string, visible: ComputedRef<boolean>) {
  const snapshot = shallowRef<SystemCareSnapshot | null>(null);
  const folder = shallowRef<SystemCareContext['folder']>(null);
  const parents = shallowRef<Location[]>([]);
  const protectedRoot = ref(false);
  const protecting = ref(false);
  const root = computed(() => parents.value[0] ?? folder.value);
  const progress = shallowRef<CareScanProgress | null>(null);
  const saved = new Map<string, SystemCareSnapshot>();
  const recursive = ref(true);
  const drive = shallowRef<CareFolder | null>(null);
  const personal = ref(false);
  const libraries = ref(false);
  const mappedAt = ref(0);
  const fromSaved = ref(false);
  const mapping = ref('');
  const mapIssue = ref('');
  const occupied = computed(
    () =>
      working.value > 0 ||
      tabs.some((tab) => tab.kind === 'tool' && tab.tool === 'capture' && (isRunning(tab) || hasUnsaved(tab))),
  );
  const waitingForJob = 'Waiting for the current job to finish. The map starts by itself.';
  const queued = ref(false);
  const inLine = useWaiting(mapping);
  let requestedPersonal = false;
  let requestedLibraries = false;
  function stopMap() {
    const waited = queued.value;
    queued.value = false;
    const id = mapping.value;
    if (!id && !waited) return;
    mapping.value = '';
    mapIssue.value = 'Check stopped. The previous map is unchanged.';
    if (id) void call('cancelSystemCare', { id }).catch(() => {});
  }
  async function finishDrive(id: string, include: boolean, media: boolean, remembered: boolean) {
    try {
      const reading = await call('careSpaceDeep', { id, personal: include, libraries: media });
      if (mapping.value !== id) return;
      if (!reading?.space || !Array.isArray(reading.rows)) throw new Error();
      drive.value = reading;
      fromSaved.value = false;
      mappedAt.value = Date.now();
    } catch {
      if (mapping.value === id)
        mapIssue.value = `Showing the ${remembered ? 'saved map' : 'first reading'}. Recheck to finish measuring.`;
    } finally {
      if (mapping.value === id) mapping.value = '';
    }
  }

  const approved = computed(() => settings.careFolderChoice === true && !savingSettings.value);
  // Switching off invalidates both readings, including pending replies in another tab.
  watch(
    [() => settings.careFolderChoice, () => settings.careProtectedChoice],
    () => {
      stopMap();
      drive.value = null;
      mappedAt.value = 0;
      personal.value = libraries.value = false;
    },
    { flush: 'sync' },
  );
  async function mapDrive(include = approved.value, media = approved.value) {
    if (visible.value && !mapping.value) await readMap(include, media);
  }
  async function readMap(include: boolean, media: boolean) {
    requestedPersonal = include;
    requestedLibraries = media;
    if ((!include && personal.value) || (!media && libraries.value)) {
      drive.value = null;
      personal.value = include;
      libraries.value = media;
      mappedAt.value = 0;
    }
    if (occupied.value) {
      mapIssue.value = waitingForJob;
      queued.value = true;
      return;
    }
    queued.value = false;
    const id = crypto.randomUUID();
    mapping.value = id;
    mapIssue.value = '';
    let remembered: CareFolder | null = null;
    if (include && !drive.value && settings.careSaveMap === true) {
      try {
        const cached = await call('careSavedMap');
        if (mapping.value === id && cached?.map && typeof cached.map === 'object') {
          remembered = drive.value = cached.map as CareFolder;
          personal.value = include;
          libraries.value = media;
          mappedAt.value = cached.savedAt;
          fromSaved.value = true;
        }
      } catch {
        // Ignore a missing or unreadable saved map and proceed with a live scan.
      }
      if (mapping.value !== id) return;
    }
    try {
      const reading = await call('careSpace', { id, personal: include, ...(media ? { libraries: true } : {}) });
      if (mapping.value !== id) return;
      if (!reading || !Array.isArray(reading.rows)) throw new Error();
      const early = remembered && reading.space?.continuing === true;
      // The first reading stops early, so the saved map says more. Free space is always the current one.
      drive.value = early ? { ...remembered!, free: reading.free, capacity: reading.capacity } : reading;
      personal.value = include;
      libraries.value = media;
      if (!early) {
        mappedAt.value = Date.now();
        fromSaved.value = false;
      }
      if (reading.space?.continuing) {
        // The first result is useful immediately. Scope changes and cancellation invalidate the background reading.
        const next = crypto.randomUUID();
        mapping.value = next;
        void finishDrive(next, include, media, !!early);
      }
    } catch {
      if (mapping.value === id) {
        // A failed refresh must not make an old free-space figure look current in Overview.
        drive.value = null;
        mappedAt.value = 0;
        mapIssue.value = 'Could not check the drive. Try again when it is available.';
      }
    } finally {
      if (mapping.value === id) mapping.value = '';
    }
  }
  watch(occupied, (count) => {
    if (count && mapping.value) {
      stopMap();
      queued.value = true;
      mapIssue.value = waitingForJob;
    } else if (!count && queued.value) void readMap(requestedPersonal, requestedLibraries);
  });
  const error = ref('');
  const revision = ref(0);
  const pending = ref<'choose' | 'review' | null>(null);
  const busy = computed(() => pending.value !== null);

  // No polling when idle, when reviewing the workspace only, or after cancellation.
  const scanId = computed(() => (pending.value === 'review' && folder.value ? tabId + '-' + revision.value : null));
  let pauseRequest: boolean | undefined;
  watch(scanId, (id, _, invalidate) => {
    progress.value = null;
    pauseRequest = undefined;
    if (!id) return;
    let active = true;
    let timer: ReturnType<typeof setTimeout>;
    async function read() {
      if (!id || !active) return;
      const paused = pauseRequest;
      pauseRequest = undefined;
      try {
        const next = await call('careScanProgress', { id, paused });
        if (active && next) progress.value = next;
      } catch {
        if (active && paused !== undefined) error.value = 'Could not change the check. Cancel and try again.';
      }
      if (active) timer = setTimeout(read, 240);
    }
    timer = setTimeout(read, 200);
    invalidate(() => {
      active = false;
      clearTimeout(timer);
    });
  });

  function forget(scope: SystemCareContext['folder']) {
    if (scope) void call('forgetCareFolder', { grant: scope.grant }).catch(() => {});
  }

  function cancel() {
    if (!pending.value) return;
    if (pending.value === 'review') {
      const id = `${tabId}-${revision.value}`;
      // Ignore a late reply even if the native check finished just before cancellation.
      void call('cancelSystemCare', { id }).catch(() => {});
      error.value = 'Review stopped. Refresh to check again.';
    }
    revision.value++;
    pending.value = null;
  }

  async function refresh(scope = folder.value, navigating = false) {
    if (visible.value && !busy.value) await review(scope, navigating);
  }
  async function review(scope: SystemCareContext['folder'], navigating: boolean) {
    const current = ++revision.value;
    pending.value = 'review';
    if (!navigating && folder.value?.grant !== scope?.grant) {
      recursive.value = true;
      saved.clear();
      forget(root.value);
      parents.value = [];
      protectedRoot.value = false;
    }
    folder.value = scope;
    snapshot.value = null;
    error.value = '';
    try {
      const result = await call('systemCare', {
        id: `${tabId}-${current}`,
        grant: scope?.grant,
        recursive: !!scope && recursive.value,
      });
      if (current !== revision.value) return;
      // A child can reuse the parent walk. Do not present an older observation as fresh.
      const parent = parents.value.at(-1);
      const when = navigating && parent ? saved.get(parent.grant)?.observedAt : undefined;
      const reading = when && when < result.observedAt ? { ...result, observedAt: when } : result;
      snapshot.value = reading;
      if (scope && result.folder) saved.set(scope.grant, reading);
      if (scope && !result.folder)
        error.value = 'Folder details are unavailable. Reconnect the drive or choose another local folder.';
    } catch {
      if (current === revision.value) {
        error.value = scope
          ? 'Could not review this folder. Choose another or remove it from this review.'
          : 'Could not read the local snapshot. Refresh to try again.';
      }
    } finally {
      if (current === revision.value) pending.value = null;
    }
  }

  async function chooseFolder() {
    if (!visible.value || busy.value) return;
    const current = revision.value;
    pending.value = 'choose';
    try {
      const chosen = await call('pickCareFolder');
      if (!chosen) return;
      if (current !== revision.value) return forget(chosen);
      if (!chosen.folder || !chosen.grant) {
        forget(chosen);
        error.value = 'Choose a folder for this review.';
        return;
      }
      pending.value = null;
      await review({ grant: chosen.grant, name: chosen.name }, false);
    } catch {
      if (current === revision.value) error.value = 'Could not open the folder picker. Try choosing a folder again.';
    } finally {
      if (current === revision.value) pending.value = null;
    }
  }

  async function enter(token: string) {
    const parent = folder.value;
    if (
      !visible.value ||
      busy.value ||
      !parent ||
      !snapshot.value?.folder?.rows.some((row) => row.directory && row.token === token)
    )
      return;
    const current = revision.value;
    pending.value = 'choose';
    try {
      const next = await call('enterCareFolder', { grant: parent.grant, token });
      if (current !== revision.value) return forget(next);
      parents.value = [...parents.value, parent];
      pending.value = null;
      await review({ grant: next.grant, name: next.name }, true);
    } catch {
      if (current === revision.value) error.value = 'Could not open this folder. Go back or refresh the reading.';
    } finally {
      if (current === revision.value) pending.value = null;
    }
  }

  function back(index: number) {
    const chosen = parents.value[index];
    if (!visible.value || busy.value || !chosen) return;
    forget(parents.value[index + 1] ?? folder.value);
    if (folder.value) saved.delete(folder.value.grant);
    for (const parent of parents.value.slice(index + 1)) saved.delete(parent.grant);
    parents.value = parents.value.slice(0, index);
    const cached = saved.get(chosen.grant);
    if (cached && recursive.value) {
      revision.value++;
      folder.value = chosen;
      snapshot.value = cached;
      error.value = '';
    } else void refresh(chosen, true);
  }

  async function protect() {
    const original = root.value;
    if (!original || busy.value || !visible.value || protecting.value) return;
    protecting.value = true;
    try {
      const active = await call('careReference', { grant: original.grant, protect: !protectedRoot.value });
      if (root.value?.grant === original.grant) protectedRoot.value = active;
    } catch {
      if (root.value?.grant === original.grant) error.value = 'Could not confirm protection. Keep this folder out of cleanup.';
    } finally {
      protecting.value = false;
    }
  }

  provide(
    folderControls,
    reactive({
      drive,
      mappedAt,
      fromSaved,
      personal,
      libraries,
      mapping: computed(() => !!mapping.value),
      queued,
      mapIssue: computed(
        () => mapIssue.value || (inLine.value ? 'Waiting for other checks to finish. The map goes on by itself.' : ''),
      ),
      mapDrive,
      stopMap,
      trail: computed(() => parents.value.map((p) => p.name)),
      root: computed(() => root.value?.name ?? ''),
      protected: protectedRoot,
      protecting,
      progress,
      enter,
      back,
      protect,
      pause: () => {
        if (progress.value && scanId.value) pauseRequest = !progress.value.paused;
      },
    }),
  );

  watch(
    visible,
    (shown) => {
      if (shown && !revision.value) void refresh();
    },
    { immediate: true, flush: 'sync' },
  );
  onBeforeUnmount(() => {
    cancel();
    stopMap();
    forget(root.value);
  });

  return { drive, mapDrive, stopMap, recursive, busy, pending, revision, folder, snapshot, error, refresh, chooseFolder, cancel };
}
