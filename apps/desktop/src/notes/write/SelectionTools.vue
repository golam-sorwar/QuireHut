<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, useTemplateRef, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import type { Leaf, Look } from '@/lib/markdown/inline';
import type { IconName } from '@/lib/icons';
import type { Span } from '@/lib/markdown/text';
import { label, modals } from '@/lib/shortcuts';
import { relative } from '../links/references';
import { leafAt, relink } from './edits';
import type FinishedText from './FinishedText.vue';
import { useReach } from './reach';

/** A few tools beside selected words, and where a link under the cursor leads. They wait until the mouse is let go. */
const props = defineProps<{ field: InstanceType<typeof FinishedText>; selection: Span; off: boolean }>();
const emit = defineEmits<{ follow: [leaf: Leaf] }>();
const tools: [Look, string, IconName, string?][] = [
  ['strong', 'Bold', 'bold', 'Mod+B'],
  ['em', 'Italic', 'italic', 'Mod+I'],
  ['under', 'Underline', 'underline', 'Mod+U'],
  ['strike', 'Strike through', 'strike', 'Mod+Shift+X'],
  ['mark', 'Highlight', 'highlight', 'Mod+Shift+H'],
  ['code', 'Code', 'code', 'Mod+E'],
];
const held = ref(false),
  gone = ref(false),
  asking = ref(false),
  address = ref('');
const bar = useTemplateRef<HTMLElement>('bar'),
  input = useTemplateRef<HTMLInputElement>('input'),
  spot = shallowRef({ left: '0px', top: '0px' });
const {
  inside,
  enter,
  on: reach,
} = useReach(
  () => bar.value,
  () => props.field.focus(),
);
const some = computed(() => props.selection.end > props.selection.start);
const leaf = computed(() => (some.value ? null : leafAt(props.field.text(), props.selection.end)));
const linked = computed(() => leaf.value && leaf.value.kind !== 'picture');
const on = computed(
  () =>
    !props.off &&
    !modals.open &&
    !held.value &&
    !gone.value &&
    !!props.field.spot &&
    (asking.value || ((props.field.here || inside.value) && (some.value || !!linked.value))),
);
async function place() {
  if (!on.value) return;
  await nextTick();
  const el = bar.value,
    r = props.field.spot;
  if (!el || !r) return;
  const over = r.top - el.offsetHeight - 8,
    left = some.value ? r.left + r.width / 2 - el.offsetWidth / 2 : r.left - 16;
  spot.value = {
    left: Math.max(8, Math.min(left, window.innerWidth - el.offsetWidth - 8)) + 'px',
    top: (over > 8 && some.value ? over : r.bottom + 8) + 'px',
  };
}
watch(on, (now) => now || (inside.value = false));
watch([on, () => props.field.spot, asking], place, { flush: 'post', immediate: true });
watch(
  () => props.selection,
  () => {
    gone.value = false;
    asking.value = false;
  },
);
function ask() {
  address.value = leaf.value?.to ?? '';
  asking.value = true;
  void nextTick(() => input.value?.focus());
}
function apply() {
  const to = address.value.trim();
  asking.value = false;
  if (to) {
    if (some.value) props.field.look('link', to);
    else {
      const r = relink(props.field.text(), props.selection.end, to);
      if (r) props.field.apply(r);
    }
  }
  props.field.focus();
}
function remove() {
  const r = relink(props.field.text(), props.selection.end, null);
  if (r) props.field.apply(r);
  props.field.focus();
}
function cancel() {
  asking.value = false;
  gone.value = true;
  props.field.focus();
}
const down = (e: PointerEvent) => {
  if (!bar.value?.contains(e.target as Node)) held.value = true;
};
// The browser settles the selection after the button is let go.
const up = () => setTimeout(() => (held.value = false));
onMounted(() => {
  document.addEventListener('pointerdown', down, true);
  document.addEventListener('pointerup', up, true);
  document.addEventListener('pointercancel', up, true);
});
onBeforeUnmount(() => {
  document.removeEventListener('pointerdown', down, true);
  document.removeEventListener('pointerup', up, true);
  document.removeEventListener('pointercancel', up, true);
});
defineExpose({
  ask,
  /** Whether a link at the cursor has tools. An address that is only written out has none. */
  linked: computed(() => !!linked.value && (leaf.value?.kind === 'note' || !leaf.value?.address)),
  /** Takes the keyboard to the tools of a link. */
  enter: () => {
    gone.value = false;
    void enter();
  },
  /** Closes the tools. True when there were any, so that the key means nothing else. */
  close: () => {
    if (!on.value || !some.value) return false;
    gone.value = true;
    return true;
  },
});
</script>
<template>
  <Teleport to="body">
    <div
      v-if="on"
      ref="bar"
      class="selection-tools"
      role="group"
      :aria-label="some ? 'Selected text' : 'Link'"
      :style="spot"
      v-on="reach"
      @keydown.esc.stop.prevent="cancel"
      @mousedown="(e) => (e.target as HTMLElement).tagName !== 'INPUT' && e.preventDefault()"
    >
      <form v-if="asking" class="row" @submit.prevent="apply">
        <input ref="input" v-model="address" class="input" aria-label="Link address" placeholder="https://" maxlength="2000" />
        <button type="submit" class="btn quiet text">Apply</button>
      </form>
      <template v-else-if="some">
        <button
          v-for="[look, name, icon, combo] of tools"
          :key="look"
          type="button"
          class="btn quiet"
          :title="name + (combo ? ' (' + label(combo) + ')' : '')"
          :aria-label="'Selection: ' + name"
          :aria-pressed="field.looks.has(look)"
          @click="field.look(look)"
        >
          <AppIcon :name="icon" :size="18" />
        </button>
        <button type="button" class="btn quiet" title="Link" aria-label="Selection: Link" @click="ask">
          <AppIcon name="link" :size="18" />
        </button>
      </template>
      <template v-else-if="leaf">
        <button v-if="leaf.kind === 'note'" type="button" class="btn quiet text" @click="emit('follow', leaf)">
          <AppIcon name="note" :size="16" />Open {{ leaf.to }}
        </button>
        <template v-else>
          <span class="address clip selectable" :title="leaf.to">{{ leaf.to }}</span>
          <template v-if="!leaf.address">
            <button v-if="relative(leaf.to ?? '')" type="button" class="btn quiet text" @click="emit('follow', leaf)">
              Open note
            </button>
            <button type="button" class="btn quiet" title="Change the link" aria-label="Change the link" @click="ask">
              <AppIcon name="pen" :size="16" />
            </button>
            <button type="button" class="btn quiet" title="Remove the link" aria-label="Remove the link" @click="remove">
              <AppIcon name="close" :size="16" />
            </button>
          </template>
        </template>
      </template>
    </div>
  </Teleport>
</template>
<style scoped>
.selection-tools {
  position: fixed;
  z-index: 60;
  display: flex;
  align-items: center;
  gap: 4px;
  padding: 4px;
  border: 1px solid var(--line);
  border-radius: 12px;
  background: var(--panel);
  color: var(--ink);
  box-shadow: var(--shadow-3);
  font-size: 13px;
}
.btn {
  min-width: 32px;
  height: 32px;
  padding: 0;
  justify-content: center;
}
.btn.text {
  padding: 0 12px;
  max-width: 320px;
}
.address {
  max-width: 320px;
  padding: 0 8px;
  color: var(--muted);
}
.input {
  width: 240px;
}
</style>
