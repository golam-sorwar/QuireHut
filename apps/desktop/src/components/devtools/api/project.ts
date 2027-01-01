import { computed, onBeforeUnmount, ref, watch, type Ref } from 'vue';
import type { ApiProject } from '@/bindings/ApiProject';
import { call } from '@/lib/bridge';
import { notify, settings, refreshHistory } from '@/lib/store';
import { strayWords } from './checks';
import { rememberMethods } from './covers';
import { readDraft, writeDraft } from './draft';
import { projectFormat, projectProblem, serializable, type Secrets } from './request';

type Saved = { name?: string; handle?: string; changed?: boolean; earlier?: string };

export function projectFile(
  project: Ref<ApiProject>,
  file: Readonly<Ref<string>>,
  baseline: Ref<string>,
  credentials: Secrets,
  known: Readonly<Ref<readonly string[]>>,
  busy: Ref<boolean>,
  failure: Ref<string>,
  status: Ref<string>,
  recoverable: boolean,
) {
  const handle = ref('');
  let timer: ReturnType<typeof setTimeout> | undefined,
    ready = false,
    closed = false;
  const recovery = ref<ApiProject>(),
    changed = ref(false);
  function closeFile() {
    if (handle.value) void call('apiStudio', { ask: { act: 'closeProject', handle: handle.value } }).catch(() => {});
    handle.value = '';
  }
  function draft(snapshot: ApiProject | null) {
    clearTimeout(timer);
    timer = undefined;
    if (!recoverable) return Promise.resolve();
    return writeDraft(snapshot, () => {
      if (!closed) failure.value = 'Could not update recovery. Save your project to a file.';
    });
  }
  let told = '';
  /** Says once that the work is not kept. The next message is only shown after it was kept again. */
  function tell(problem: string, leaving: boolean) {
    if (told) return;
    told = 'This work can’t be recovered yet if the app closes. ' + problem;
    // Another message can hold a button that is still needed, and nobody sees this page any more after leaving it.
    if (leaving || status.value) notify('Not kept for recovery', told);
    else status.value = told;
  }
  function kept() {
    if (told && status.value === told) status.value = '';
    told = '';
  }
  function flush(leaving = false) {
    // Also called when the project is left. The timer must not write once more after that.
    clearTimeout(timer);
    timer = undefined;
    if (!ready || recovery.value) return;
    if (file.value === baseline.value) {
      kept();
      void draft(null);
      return;
    }
    const problem = projectProblem(project.value, known.value);
    if (problem) return tell(problem, leaving);
    kept();
    void draft({ ...JSON.parse(file.value), format: projectFormat });
  }
  function schedule() {
    clearTimeout(timer);
    if (ready && !recovery.value) timer = setTimeout(() => flush(), 250);
  }
  watch([file, baseline], schedule, { flush: 'sync' });
  /** `then` runs once it is known that there is nothing to recover. */
  async function start(then?: () => void) {
    if (!recoverable) return then?.();
    try {
      const source = await readDraft();
      if (closed) return;
      if (source) {
        if (projectProblem(source, [], true)) throw new Error();
        recovery.value = serializable(source);
      }
      ready = true;
      if (file.value !== baseline.value) schedule();
    } catch {
      failure.value = 'Could not load recovery. Open a saved project or start a new one.';
    }
    if (!recovery.value && !closed) then?.();
  }
  onBeforeUnmount(() => {
    if (timer !== undefined) flush(true);
    closed = true;
    closeFile();
  });
  function selectFile(next = '') {
    closeFile();
    handle.value = next;
    changed.value = false;
    ready = recoverable;
    recovery.value = undefined;
    kept();
    void draft(null);
  }
  function recover() {
    if (!recovery.value) return;
    closeFile();
    credentials.clear();
    project.value = recovery.value;
    baseline.value = '';
    recovery.value = undefined;
    schedule();
    const stray = strayWords(project.value);
    status.value =
      'Recovered unsaved work. Enter your secret values again and save the project.' +
      (stray ? ' ' + stray + '. See Checks.' : '');
  }
  let saving = false,
    again = false;
  async function save(copy = false, another = false) {
    // While one of these questions is open, the page does not hold what the file or the recovery should become.
    if (recovery.value || (changed.value && !another)) return;
    if (busy.value) {
      // Typing goes on while a file is written. A save pressed in that time must keep the newer text too.
      if (saving && !copy && !another) again = true;
      return;
    }
    busy.value = true;
    saving = true;
    failure.value = '';
    changed.value = false;
    try {
      failure.value = projectProblem(project.value, known.value);
      if (failure.value) return;
      const snapshot = file.value,
        data: ApiProject = { ...JSON.parse(snapshot), format: projectFormat };
      let result: Saved;
      if (handle.value && !copy && !another) {
        result = (await call('apiStudio', { ask: { act: 'update', handle: handle.value, project: data } })) as Saved;
        if (result.changed) {
          changed.value = true;
          return;
        }
      } else {
        const base =
          project.value.name
            .replace(/[^\p{L}\p{N} _.-]/gu, '_')
            .trim()
            .slice(0, 100) || 'Project';
        const grant = await call('pickSave', { name: base + (copy ? '.json' : another ? ' copy.api.json' : '.api.json') });
        if (!grant) return;
        result = (await call('apiStudio', { ask: { act: 'save', grant: grant.grant, copy, project: data } })) as Saved;
        if (!copy) {
          closeFile();
          handle.value = result?.handle ?? '';
        }
      }
      if (!copy) {
        if (result?.name && recoverable && settings.keepRecents) {
          rememberMethods(result.name, data.requests);
          void refreshHistory();
        }
        baseline.value = snapshot;
        if (file.value === snapshot) await draft(null);
      }
      status.value = copy ? 'Exported a copy without secret values.' : 'Project saved without secret values.';
      if (result?.earlier) status.value += ' The file as it was before is kept beside it as ' + result.earlier + '.';
    } catch {
      failure.value = 'Could not save this project. Choose a new file name and keep the project under 4 MiB.';
    } finally {
      busy.value = false;
      saving = false;
      const more = again && !closed && !changed.value && !failure.value && file.value !== baseline.value;
      again = false;
      if (more) void save();
    }
  }
  /** Whether the file already holds everything. A project without a file can always be saved. */
  const clean = computed(() => !!handle.value && file.value === baseline.value);
  return { changed, recovery, clean, start, recover, save, selectFile };
}
