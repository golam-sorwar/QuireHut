<script setup lang="ts">
import { computed, ref, useId } from 'vue';
import {
  PERMISSION_NOTES,
  detectCaptureOs,
  markFirstVisitDone,
  shouldShowFirstVisit,
  suggestedCaptureShortcuts,
  type CaptureOs,
  type StorageLike,
} from './firstVisit';

const props = withDefaults(
  defineProps<{
    os?: CaptureOs;
    storage?: StorageLike | null;
    showPermissionNote?: boolean;
  }>(),
  {
    showPermissionNote: true,
  },
);

const emit = defineEmits<{
  (e: 'turn-on'): void;
  (e: 'dismiss'): void;
}>();

const headingId = useId();
const visible = ref(shouldShowFirstVisit(props.storage));
const resolvedOs = computed<CaptureOs>(() => props.os ?? detectCaptureOs());
const permissionNote = computed(() => PERMISSION_NOTES[resolvedOs.value]);
const shortcuts = computed(() => suggestedCaptureShortcuts(resolvedOs.value));

function finish(event: 'turn-on' | 'dismiss') {
  if (!visible.value) return;
  markFirstVisitDone(props.storage);
  visible.value = false;
  if (event === 'turn-on') emit('turn-on');
  else emit('dismiss');
}

function turnOn() {
  finish('turn-on');
}

function notNow() {
  finish('dismiss');
}
</script>

<template>
  <section v-if="visible" class="first-visit" role="region" :aria-labelledby="headingId" @keydown.esc.stop.prevent="notNow">
    <div class="header">
      <h2 :id="headingId">Welcome to Capture</h2>
      <p class="lead">
        Take screenshots, record your screen and pull text from pictures. Everything stays on this computer and is never uploaded.
      </p>
    </div>

    <div v-if="showPermissionNote && permissionNote" class="note" data-testid="permission-note">
      <h3>Permissions</h3>
      <p>{{ permissionNote }}</p>
    </div>

    <div class="shortcuts" data-testid="suggested-shortcuts">
      <h3>Suggested shortcuts</h3>
      <p class="hint">Off until you turn them on. You can change or turn them off any time in Settings.</p>
      <dl class="shortcut-list">
        <div v-for="item in shortcuts" :key="item.id" class="shortcut-row">
          <dt>{{ item.label }}</dt>
          <dd>
            <kbd>{{ item.keys }}</kbd>
          </dd>
        </div>
      </dl>
    </div>

    <div class="actions">
      <button type="button" class="btn primary" @click="turnOn">Turn on</button>
      <button type="button" class="btn quiet" @click="notNow">Not now</button>
    </div>
  </section>
</template>

<style scoped>
.first-visit {
  display: flex;
  flex-direction: column;
  gap: var(--gap-4);
  width: 100%;
  max-width: 560px;
  max-height: calc(100vh - 32px);
  overflow: auto;
  margin: 0 auto;
  padding: var(--gap-5);
  border: 1px solid var(--line);
  border-radius: var(--r-l);
  background: var(--panel);
  color: var(--ink);
  box-shadow: var(--shadow-1);
}

.header {
  display: flex;
  flex-direction: column;
  gap: var(--gap-2);
}

.header h2 {
  font-family: var(--display);
  font-size: var(--text-xl);
  line-height: 1.25;
}

.lead {
  color: var(--muted);
  font-size: var(--text-m);
  line-height: 1.45;
}

.note,
.shortcuts {
  display: flex;
  flex-direction: column;
  gap: var(--gap-2);
  padding: var(--gap-3) var(--gap-4);
  border: 1px solid var(--line);
  border-radius: var(--r);
  background: var(--sunken);
}

.note h3,
.shortcuts h3 {
  font-size: var(--text);
  font-weight: 600;
}

.note p,
.hint {
  color: var(--muted);
  font-size: var(--text-s);
  line-height: 1.45;
}

.shortcut-list {
  display: flex;
  flex-direction: column;
  gap: var(--gap-2);
  margin-top: var(--gap-1);
}

.shortcut-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--gap-3);
  font-size: var(--text);
}

.shortcut-row dt {
  color: var(--ink);
}

.shortcut-row kbd {
  display: inline-block;
  padding: 2px 7px;
  border: 1px solid var(--line-strong);
  border-radius: var(--r-s);
  background: var(--raised);
  color: var(--ink);
  font: 500 var(--text-s) / 1.3 var(--font);
  white-space: nowrap;
}

.actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--gap-2);
}
</style>
