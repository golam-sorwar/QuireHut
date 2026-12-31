<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, useId, watch } from 'vue';
import { remembered } from './panels';
import AppIcon from '@/components/AppIcon.vue';
import { modals, useVisible } from '@/lib/shortcuts';

/** With a name for its size, the panel can be made wider or narrower and keeps that for the next time. */
const props = withDefaults(
  defineProps<{ title: string; size?: string; most?: number; autoFocus?: boolean; resetOnTitle?: boolean }>(),
  {
    most: 520,
    autoFocus: true,
    resetOnTitle: true,
  },
);
const least = 240;
const width = props.size ? remembered<number>('size.' + props.size, 320) : undefined;
const resize = (to: number) => width && (width.value = Math.round(Math.max(least, Math.min(props.most, to))));
function drag(event: PointerEvent) {
  if (!(event.currentTarget as HTMLElement).hasPointerCapture(event.pointerId)) return;
  resize(panel.value!.getBoundingClientRect().right - event.clientX);
}
function arrow(event: KeyboardEvent) {
  const to = { ArrowLeft: width!.value + 16, ArrowRight: width!.value - 16, Home: least, End: props.most }[event.key];
  if (to === undefined) return;
  event.preventDefault();
  resize(to);
}
const emit = defineEmits<{ close: [] }>();
const panel = ref<HTMLElement>(),
  close = ref<HTMLButtonElement>();
const id = useId();
const visible = useVisible();
const compact = matchMedia('(max-width: 1024px)');
const drawer = ref(compact.matches);
let opener: HTMLElement | null;

function layout() {
  if (
    compact.matches &&
    visible.value &&
    !modals.open &&
    panel.value?.querySelector('[role="separator"][aria-orientation="vertical"]:focus')
  )
    close.value?.focus();
  drawer.value = compact.matches;
}
function enter() {
  if (!visible.value || modals.open) return;
  const current = document.activeElement;
  if (current instanceof HTMLElement && current !== document.body && !panel.value?.contains(current)) opener = current;
  close.value?.focus();
}
function escape(event: KeyboardEvent) {
  if (event.defaultPrevented || event.isComposing || !visible.value || modals.open) return;
  event.preventDefault();
  event.stopPropagation();
  emit('close');
}
onMounted(() => {
  compact.addEventListener('change', layout);
  if (props.autoFocus) enter();
});
watch(
  () => props.title,
  () => {
    if (props.autoFocus) enter();
  },
  { flush: 'post' },
);
onBeforeUnmount(() => {
  compact.removeEventListener('change', layout);
  if (!props.autoFocus || !visible.value || modals.open) return;
  if (document.activeElement !== document.body && !panel.value?.contains(document.activeElement)) return;
  if (opener?.isConnected) opener.focus();
});
</script>

<template>
  <aside
    ref="panel"
    :class="{ 'work-drawer': drawer }"
    :aria-labelledby="id"
    :style="width && !drawer ? { width: `min(${width}px, 60%)` } : undefined"
    @keydown.esc="escape"
  >
    <div
      v-if="width && !drawer"
      class="edge"
      role="separator"
      tabindex="0"
      aria-orientation="vertical"
      :aria-label="'Width of ' + title"
      :aria-valuenow="width"
      :aria-valuemin="least"
      :aria-valuemax="most"
      @pointerdown="($event.currentTarget as HTMLElement).setPointerCapture($event.pointerId)"
      @pointermove="drag"
      @dblclick="resize(320)"
      @keydown="arrow"
    />
    <header class="row">
      <h2 :id="id" class="grow">{{ title }}</h2>
      <button
        type="button"
        ref="close"
        class="icon-btn"
        :aria-label="'Close ' + title"
        :title="'Close ' + title"
        @click="emit('close')"
      >
        <AppIcon name="close" />
      </button>
    </header>
    <div :key="resetOnTitle ? title : undefined" class="scroll"><slot /></div>
  </aside>
</template>
<style scoped>
aside {
  position: relative;
  display: flex;
  flex-direction: column;
  min-height: 0;
  width: min(320px, 100%);
  min-width: 0;
  margin-left: auto;
  border-left: 1px solid var(--line);
  background: var(--panel);
  overflow-wrap: anywhere;
}
header {
  padding: var(--gap-3) var(--gap-3) var(--gap-3) var(--gap-4);
  border-bottom: 1px solid var(--line);
}
.edge {
  position: absolute;
  z-index: 2;
  inset: 0 auto 0 -4px;
  width: 8px;
  cursor: col-resize;
  touch-action: none;
}
.edge:hover,
.edge:focus-visible {
  background: linear-gradient(to right, transparent 3px, var(--accent, var(--action)) 3px 5px, transparent 5px);
  outline: none;
}
.scroll {
  min-height: 0;
  padding: var(--gap-4);
  overflow-x: hidden;
}
/* A low window needs its height for the content of the panel. */
@media (max-height: 420px) {
  header {
    padding-block: var(--gap-1);
  }
  .scroll {
    padding-block: var(--gap-2);
  }
}
/* Keep the drawer in its own work area so a hidden tab hides it too. */
:global(:where(:has(> aside.work-drawer))) {
  position: relative;
}
aside.work-drawer {
  position: absolute;
  inset: 0 0 0 auto;
  z-index: 20;
  min-width: min(320px, 100%);
  max-width: min(360px, 100%);
  box-shadow: var(--shadow-2);
}
</style>
