<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, useId, useTemplateRef, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import type { WorkAction } from './action';

/** The list that "/" opens while writing. The text keeps the focus, so the letters after "/" narrow the list. */
const props = defineProps<{
  items: readonly WorkAction[];
  query: string;
  place: { left: number; top: number; bottom: number };
}>();
const emit = defineEmits<{ pick: [item: WorkAction] }>();
const at = ref(0),
  id = useId(),
  box = useTemplateRef<HTMLElement>('box'),
  spot = ref({ left: '0px', top: '0px' });
const found = computed(() => {
  const q = props.query.trim().toLocaleLowerCase();
  return props.items.filter(
    (i) =>
      !i.disabled &&
      (!q ||
        i.label
          .toLocaleLowerCase()
          .split(' ')
          .some((w) => w.startsWith(q)) ||
        i.label.toLocaleLowerCase().startsWith(q)),
  );
});
watch(
  [found, () => props.place],
  async () => {
    at.value = Math.min(at.value, Math.max(0, found.value.length - 1));
    await nextTick();
    const height = box.value?.offsetHeight ?? 0,
      width = box.value?.offsetWidth ?? 0;
    const below = props.place.bottom + 4 + height < window.innerHeight - 8;
    spot.value = {
      left: Math.max(8, Math.min(props.place.left, window.innerWidth - width - 8)) + 'px',
      top: Math.max(8, below ? props.place.bottom + 4 : props.place.top - height - 4) + 'px',
    };
  },
  { immediate: true },
);
watch(
  () => props.query,
  () => (at.value = 0),
);
/** True when the key belonged to the list. */
function key(e: KeyboardEvent): boolean {
  const n = found.value.length;
  if (!n || e.isComposing) return false;
  if (e.key === 'ArrowDown') at.value = (at.value + 1) % n;
  else if (e.key === 'ArrowUp') at.value = (at.value + n - 1) % n;
  else if (e.key === 'Enter' || e.key === 'Tab') emit('pick', found.value[at.value]!);
  else return false;
  void nextTick(() => box.value?.querySelector('[aria-selected="true"]')?.scrollIntoView?.({ block: 'nearest' }));
  return true;
}
/** The keyboard stays in the text, so the text has to tell a screen reader which choice is meant. */
let field: Element | null = null;
const names = ['aria-controls', 'aria-activedescendant', 'aria-autocomplete'] as const;
watch(
  [found, at],
  () => {
    field ??= document.activeElement;
    if (!field?.matches('textarea,input,[role=textbox]')) return;
    if (!found.value.length) return away();
    field.setAttribute('aria-controls', id);
    field.setAttribute('aria-autocomplete', 'list');
    field.setAttribute('aria-activedescendant', id + '-' + at.value);
  },
  { immediate: true, flush: 'post' },
);
const away = () => names.forEach((name) => field?.removeAttribute(name));
onBeforeUnmount(away);
/** A list that opens under a resting mouse is no choice of the mouse. Only moving it over the list is. */
let mouse = '';
function hover(e: PointerEvent, i: number) {
  const now = e.clientX + ' ' + e.clientY;
  if (mouse && mouse !== now) at.value = i;
  mouse = now;
}
defineExpose({ key });
</script>
<template>
  <Teleport to="body">
    <div v-if="found.length" :id="id" ref="box" class="insert-menu scroll" role="listbox" aria-label="Insert" :style="spot">
      <div
        v-for="(item, i) of found"
        :id="id + '-' + i"
        :key="item.label"
        role="option"
        class="choice"
        :aria-selected="i === at"
        @mousedown.prevent
        @pointermove="hover($event, i)"
        @click="emit('pick', item)"
      >
        <AppIcon v-if="item.icon" :name="item.icon" :size="18" />{{ item.label }}
      </div>
    </div>
  </Teleport>
</template>
<style scoped>
.insert-menu {
  position: fixed;
  z-index: 60;
  min-width: 208px;
  max-height: 264px;
  overflow: auto;
  padding: 4px;
  border: 1px solid var(--line);
  border-radius: 12px;
  background: var(--panel);
  color: var(--ink);
  box-shadow: var(--shadow-3);
  font-size: 13px;
}
.choice {
  display: flex;
  align-items: center;
  gap: 8px;
  min-height: 32px;
  padding: 0 12px 0 8px;
  border-radius: 8px;
  cursor: default;
}
.choice[aria-selected='true'] {
  background: var(--sunken);
}
</style>
