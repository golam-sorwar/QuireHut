<script setup lang="ts">
import { computed, nextTick, ref, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import DropMenu from '@/components/work/DropMenu.vue';
import type { MenuEntry } from '@/components/work/action';
import type { Kept } from './kept';
import { reason } from './read';
import {
  MOST_VIEWS,
  newId,
  newName,
  said,
  same,
  saved,
  shown,
  type FileViews,
  type Filter,
  type SavedView,
  type Sort,
  type WrittenView,
} from './views';

/** The saved views of a sheet: rows and order that a person can return to. */
const props = defineProps<{
  sheet: string;
  filters: Filter[];
  sort: Sort[];
  /** The columns of the file that are shown, and their headings. */
  columns: number[];
  headings: string[];
  inFile?: FileViews;
  kept: Kept;
  disabled: boolean;
  /** Not while the sheet is read again, as its filter is not there yet. */
  ready: boolean;
  /** Whether the workbook can take a view now, and the step that puts it there. */
  editable: boolean;
  say: () => Promise<{ view?: WrittenView; why?: string } | undefined>;
  change: (step: Record<string, unknown>) => Promise<unknown>;
}>();
const emit = defineEmits<{ show: [filters: Filter[], sort: Sort[]]; message: [text: string]; failed: [text: string] }>();
type Listed = SavedView & { local: boolean };
const all = computed<Listed[]>(() => [
  ...(props.inFile?.list ?? []).map((v) => ({ ...v, local: false })),
  ...props.kept.viewsOf(props.sheet).map((v) => ({ ...v, local: true })),
]);
const now = computed(() => ({ filters: props.filters, sort: props.sort }));
const plain = computed(() => !props.filters.length && !props.sort.length);
const onScreen = (v: SavedView) => shown(v, props.columns, props.headings);
const isShown = (v: SavedView) => {
  const there = onScreen(v);
  return !!there && !plain.value && same(there, now.value);
};
/** The view that was opened last. It stays chosen while its rules are changed, so that it can take them over. */
const chosen = ref('');
const current = computed(() => all.value.find((v) => v.id === chosen.value));
const unchanged = computed(() => !!current.value && isShown(current.value));
watch(
  [now, all, () => props.ready],
  () => {
    if (!props.ready) return;
    if (plain.value) chosen.value = '';
    else if (!unchanged.value) chosen.value = all.value.find(isShown)?.id ?? chosen.value;
  },
  { immediate: true },
);
function open(v: SavedView) {
  const there = onScreen(v);
  if (!there) return;
  chosen.value = v.id;
  emit('show', there.filters, there.sort);
}
const items = computed<MenuEntry[]>(() => {
  const list: MenuEntry[] = [{ label: 'All rows', checked: plain.value, run: () => emit('show', [], []) }];
  for (const v of all.value) {
    const gone = !onScreen(v);
    list.push({
      label: v.name + (gone ? ' (its columns changed)' : ''),
      divide: list.length === 1,
      checked: isShown(v),
      disabled: gone,
      run: () => open(v),
    });
  }
  const more = props.inFile?.more;
  if (more)
    list.push({
      label: more === 1 ? '1 more view opens only in Excel' : `${more} more views open only in Excel`,
      divide: list.length === 1,
      disabled: true,
      run: () => {},
    });
  list.push({ label: 'Save this view…', icon: 'plus', divide: true, disabled: plain.value, run: () => void ask('save') });
  const own = current.value;
  if (own) {
    const still = !own.local && !props.editable;
    list.push(
      {
        label: `Change “${own.name}” to what is shown`,
        icon: 'check',
        disabled: unchanged.value || still,
        run: () => void put(own.name, own),
      },
      { label: `Rename “${own.name}”…`, icon: 'pen', disabled: still, run: () => void ask('rename') },
      { label: `Delete “${own.name}”…`, icon: 'trash', disabled: still, run: () => void ask('delete') },
    );
  }
  return list;
});
const dialog = ref<'save' | 'rename' | 'delete'>(),
  name = ref(''),
  busy = ref(false),
  problem = ref('');
/** Where the view goes. Without a view of the workbook it stays on this computer. */
const written = ref<{ view?: WrittenView; why?: string }>();
const taken = computed(() => {
  const own = dialog.value === 'rename' ? current.value?.id : '';
  const same = (v: SavedView) => v.id !== own && v.name.toLowerCase() === name.value.trim().toLowerCase();
  return all.value.some(same);
});
async function look() {
  if (!props.editable && props.inFile) return { why: 'the workbook can’t be changed now' };
  return await props.say();
}
async function ask(what: NonNullable<typeof dialog.value>) {
  problem.value = '';
  try {
    if (what === 'save') {
      written.value = await look();
      if (!written.value) return;
      name.value = newName(all.value.map((v) => v.name));
    } else name.value = current.value?.name ?? '';
    dialog.value = what;
  } catch (e) {
    emit('failed', reason(e));
  }
}
const save = () => !props.disabled && !plain.value && void ask('save');
defineExpose({ save });
async function local(change: (list: SavedView[]) => SavedView[]) {
  await props.kept.setViews(props.sheet, change(props.kept.viewsOf(props.sheet)));
}
/** Saves what is shown as a new view, or as the one that is given. */
async function put(as: string, old?: Listed) {
  busy.value = true;
  try {
    const own = old ?? { id: newId(), name: as, local: !written.value?.view };
    if (own.local) {
      const v = { id: own.id, name: as, ...saved(props.filters, props.sort, props.columns, props.headings) };
      if (!old && all.value.length >= MOST_VIEWS) throw Error('A sheet can have up to 100 views. Delete one first.');
      await local((list) => (old ? list.map((o) => (o.id === own.id ? v : o)) : [...list, v]));
    } else {
      const answer = old ? await look() : written.value;
      if (!answer?.view)
        throw Error(`The workbook can’t keep this, because ${answer?.why || 'it changed'}. Save it as a new view instead.`);
      if ((await props.change({ op: 'view', id: own.id, name: as, view: answer.view })) === false)
        return void (dialog.value = undefined);
    }
    chosen.value = own.id;
    dialog.value = undefined;
    // The workbook says the same rules in its own words. They are shown from now on.
    await nextTick();
    const made = all.value.find((v) => v.id === own.id);
    if (made && !own.local) open(made);
    if (!own.local) emit('message', `“${as}” is in the workbook. Save a copy to keep it.`);
    else emit('message', old ? `“${as}” was changed.` : `“${as}” is saved on this computer.`);
  } catch (e) {
    if (dialog.value) problem.value = reason(e);
    else emit('failed', reason(e));
  } finally {
    busy.value = false;
  }
}
async function submit() {
  const own = current.value,
    text = name.value.trim();
  if (busy.value || (dialog.value !== 'delete' && (!text || taken.value))) return;
  if (dialog.value === 'save') return await put(text);
  if (!own) return void (dialog.value = undefined);
  busy.value = true;
  try {
    const gone = dialog.value === 'delete';
    if (own.local)
      await local((list) =>
        gone ? list.filter((v) => v.id !== own.id) : list.map((v) => (v.id === own.id ? { ...v, name: text } : v)),
      );
    else if ((await props.change({ op: 'view', id: own.id, ...(gone ? {} : { name: text }) })) === false)
      return void (dialog.value = undefined);
    dialog.value = undefined;
    if (gone) emit('message', `“${own.name}” was deleted. The rows stay as they are.`);
  } catch (e) {
    problem.value = reason(e);
  } finally {
    busy.value = false;
  }
}
const titles = { save: 'Save this view', rename: 'Rename this view', delete: 'Delete this view?' };
const rules = computed(() => [
  ...props.filters.map((f) => `${props.headings[f.col - 1]} ${said(f)}`),
  ...props.sort.map((s) => `Sorted by ${props.headings[s.col - 1]}, ${s.desc ? 'descending' : 'ascending'}`),
]);
</script>
<template>
  <DropMenu label="Saved views" :disabled="disabled" :items="items">
    <template #trigger>
      <AppIcon name="layers" :size="18" /><span v-if="current" class="name clip"
        >{{ current.name }}{{ unchanged ? '' : ', changed' }}</span
      >
    </template>
  </DropMenu>
  <Teleport to="body">
    <ModalDialog v-if="dialog" :title="titles[dialog]" @close="!busy && (dialog = undefined)">
      <form class="stack" @submit.prevent="submit">
        <template v-if="dialog !== 'delete'">
          <label
            >Name<input v-model="name" class="input" maxlength="64" required autofocus aria-label="Name of the view"
          /></label>
          <p v-if="taken" class="hint" role="status">Another view of this sheet has this name.</p>
        </template>
        <p v-else>“{{ current?.name }}” goes from the list. The rows and cells stay as they are.</p>
        <template v-if="dialog === 'save'">
          <ul>
            <li v-for="(rule, i) in rules" :key="i">{{ rule }}</li>
          </ul>
          <p v-if="written?.view" class="hint">
            Kept in the workbook when you save a copy. Excel 365 lists it under View, Sheet View, and shows filter buttons at the
            headings.
          </p>
          <p v-else class="hint">
            Kept on this computer and not in the file, because {{ written?.why }}.
            {{
              kept.lasting.value ? '' : 'It is there until you close this file, as history is off or the file is not saved yet.'
            }}
          </p>
        </template>
        <p v-if="problem" role="alert">{{ problem }}</p>
        <div class="row">
          <button type="button" class="btn" :disabled="busy" @click="dialog = undefined">Cancel</button>
          <button class="btn primary" :disabled="busy || (dialog !== 'delete' && (taken || !name.trim()))">
            {{ dialog === 'delete' ? 'Delete' : dialog === 'rename' ? 'Rename' : 'Save view' }}
          </button>
        </div>
      </form>
    </ModalDialog>
  </Teleport>
</template>
<style scoped>
.name {
  max-width: 110px;
  margin-left: 4px;
}
ul {
  margin: 0;
  padding-left: 16px;
  max-height: 160px;
  overflow: auto;
}
</style>
