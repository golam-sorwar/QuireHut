import { computed, onBeforeUnmount, provide, reactive, ref, shallowRef, watch, type ComputedRef, type InjectionKey } from 'vue';
import { call } from '@/lib/bridge';
import type { CareScanProgress } from '@/bindings/CareScanProgress';
import type { SystemCareContext, SystemCareSnapshot } from './contract';

type Location = NonNullable<SystemCareContext['folder']>;
export const folderControls: InjectionKey<{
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

/** One observation per refresh. A hidden tab never restarts a folder scan on its own. */
export function useCareReview(tabId: string, visible: ComputedRef<boolean>) {
  const snapshot = shallowRef<SystemCareSnapshot | null>(null);
  const folder = shallowRef<SystemCareContext['folder']>(null);
  const parents = shallowRef<Location[]>([]);
  const protectedRoot = ref(false);
  const protecting = ref(false);
  const root = computed(() => parents.value[0] ?? folder.value);
  const progress = shallowRef<CareScanProgress | null>(null);
  const recursive = ref(false);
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
    if (!visible.value || busy.value) return;
    const current = ++revision.value;
    pending.value = 'review';
    if (!navigating && folder.value?.grant !== scope?.grant) {
      recursive.value = false;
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
        recursive: recursive.value,
      });
      if (current !== revision.value) return;
      snapshot.value = result;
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
      await refresh({ grant: chosen.grant, name: chosen.name });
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
      if (current !== revision.value || !visible.value) return forget(next);
      parents.value = [...parents.value, parent];
      pending.value = null;
      await refresh({ grant: next.grant, name: next.name }, true);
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
    parents.value = parents.value.slice(0, index);
    void refresh(chosen, true);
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
      if (!shown) cancel();
      else if (!revision.value) void refresh();
    },
    { immediate: true, flush: 'sync' },
  );
  onBeforeUnmount(() => {
    cancel();
    forget(root.value);
  });

  return { recursive, busy, pending, revision, folder, snapshot, error, refresh, chooseFolder, cancel };
}
