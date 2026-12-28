<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, useId, useTemplateRef } from 'vue';
import { useDismiss } from '@/components/work/dismiss';
import { useSession } from './session';
/** Offers the variables of the environment while a person types `{{` in any field of `within`. */
const props = defineProps<{ within: HTMLElement | null }>();
const { active, environment, credentials, captures } = useSession();
type Field = HTMLInputElement | HTMLTextAreaElement;
const id = useId(),
  list = useTemplateRef<HTMLElement>('list');
const field = ref<Field>(),
  typed = ref(''),
  at = ref(0),
  place = ref({ left: '0px', top: '0px' });
const names = computed(() => {
  const all = new Map<string, string>();
  for (const f of active.value.variables)
    if (f.name.trim()) all.set(f.name.trim(), f.kind === 'plain' ? f.value : credentials.get(f) ? 'Hidden' : 'Not entered');
  for (const name of captures.value.get(environment.value)?.keys() ?? []) all.set(name, 'From an answer');
  const q = typed.value.toLowerCase();
  return [...all].filter(([name]) => name.toLowerCase().includes(q)).slice(0, 8);
});
const open = computed(() => !!field.value && names.value.length > 0);
const start = (el: Field) => /\{\{([^{}\r\n]*)$/.exec(el.value.slice(0, el.selectionStart ?? 0));
function close() {
  field.value?.removeAttribute('aria-controls');
  field.value?.removeAttribute('aria-activedescendant');
  field.value = undefined;
}
function point() {
  if (!open.value) return;
  field.value!.setAttribute('aria-controls', id);
  field.value!.setAttribute('aria-activedescendant', id + '-' + at.value);
}
async function look(event: Event) {
  const el = event.target as Field;
  // A password field shows dots, so what is typed there is a value and never a name.
  const text =
    el instanceof HTMLTextAreaElement || (el instanceof HTMLInputElement && ['text', 'search', 'url'].includes(el.type));
  const found = text ? start(el) : null;
  if (!found) return close();
  if (field.value !== el) close();
  field.value = el;
  typed.value = found[1]!.trimStart();
  at.value = 0;
  const box = el.getBoundingClientRect();
  let top = box.bottom + 4;
  if (el instanceof HTMLTextAreaElement) {
    const line = parseFloat(getComputedStyle(el).lineHeight) || 20;
    top = box.top + line * el.value.slice(0, el.selectionStart).split('\n').length - el.scrollTop + 12;
  }
  place.value = { left: box.left + 'px', top: top + 'px' };
  await nextTick();
  point();
  const panel = list.value;
  if (!panel) return;
  place.value = {
    left: Math.max(8, Math.min(box.left, window.innerWidth - panel.offsetWidth - 8)) + 'px',
    top: Math.max(8, Math.min(top, window.innerHeight - panel.offsetHeight - 8)) + 'px',
  };
}
function take(name: string) {
  const el = field.value!;
  const found = start(el);
  close();
  if (!found) return;
  const end = el.selectionStart!,
    rest = /^[^{}\r\n]*\}\}/.exec(el.value.slice(end));
  el.focus();
  el.setRangeText('{{' + name + '}}', found.index, end + (rest?.[0].length ?? 0), 'end');
  el.dispatchEvent(new Event('input', { bubbles: true }));
}
function key(event: KeyboardEvent) {
  if (!open.value || event.target !== field.value || event.ctrlKey || event.metaKey || event.altKey || event.isComposing) return;
  const n = names.value.length;
  if (event.key === 'ArrowDown') at.value = (at.value + 1) % n;
  else if (event.key === 'ArrowUp') at.value = (at.value + n - 1) % n;
  else if (event.key === 'Enter' || (event.key === 'Tab' && !event.shiftKey)) take(names.value[at.value]![0]);
  else if (event.key === 'Escape') close();
  else return;
  // The field itself must not start a line, leave or send as well.
  event.preventDefault();
  event.stopPropagation();
  point();
}
let host: HTMLElement | null = null;
onMounted(() => {
  host = props.within;
  host?.addEventListener('input', look);
  host?.addEventListener('keydown', key, true);
  window.addEventListener('resize', close);
});
onBeforeUnmount(() => {
  host?.removeEventListener('input', look);
  host?.removeEventListener('keydown', key, true);
  window.removeEventListener('resize', close);
});
useDismiss(
  () => open.value,
  () => [field.value, list.value],
  close,
);
</script>
<template>
  <Teleport to="body">
    <ul v-if="open" :id="id" ref="list" class="hints" role="listbox" aria-label="Variables" :style="place">
      <li
        v-for="([name, value], i) in names"
        :id="id + '-' + i"
        :key="name"
        role="option"
        :aria-selected="i === at"
        @pointerdown.prevent="take(name)"
        @pointermove="at = i"
      >
        <b class="clip">{{ name }}</b><span class="clip">{{ value || 'Empty' }}</span>
      </li>
    </ul>
  </Teleport>
</template>
<style scoped>
.hints {
  position: fixed;
  z-index: 60;
  width: min(340px, calc(100vw - 16px));
  margin: 0;
  padding: 4px;
  color: var(--ink);
  background: var(--panel);
  border: 1px solid var(--line);
  border-radius: var(--r);
  box-shadow: var(--shadow-2);
  font-size: 13px;
  list-style: none;
}
li {
  display: flex;
  gap: 12px;
  align-items: center;
  min-height: 28px;
  padding: 0 8px;
  border-radius: var(--r-s);
  cursor: pointer;
}
li[aria-selected='true'] {
  background: var(--sunken);
}
b {
  flex: 0 1 auto;
  max-width: 60%;
  font-weight: 600;
}
span {
  flex: 1;
  min-width: 0;
  color: var(--muted);
  text-align: right;
}
.clip {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
</style>
