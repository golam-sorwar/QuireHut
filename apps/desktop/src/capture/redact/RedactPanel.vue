<script setup lang="ts">
/** Covering private details by hand, and removing what is under the covers. */
import { computed, ref } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import type { CoveredArea } from './redact';

const props = defineProps<{ areas: CoveredArea[]; busy?: boolean; noticeDismissed?: boolean }>();
const emit = defineEmits<{ cover: []; 'dismiss-notice': []; 'remove-permanently': [] }>();

const confirming = ref(false);
const summary = computed(() => (props.areas.length === 1 ? '1 area is covered.' : `${props.areas.length} areas are covered.`));

function remove(): void {
  confirming.value = false;
  emit('remove-permanently');
}
</script>

<template>
  <section class="redact-panel" aria-label="Cover private data">
    <div class="group">
      <button type="button" class="btn primary cover-btn" :disabled="busy" @click="emit('cover')">
        <AppIcon name="pen" :size="16" />
        <span>Cover private data</span>
      </button>
      <p class="notice honest" role="note">
        <AppIcon name="info" :size="16" />
        <span>This opens Mark. Choose Hide and draw over each private detail. QuireHut does not look for them.</span>
      </p>
    </div>

    <p class="covered" role="status">{{ areas.length ? summary : 'Nothing is covered yet.' }}</p>

    <div
      v-if="areas.length && !noticeDismissed"
      class="original-notice"
      role="region"
      aria-label="Original kept in private library"
    >
      <p class="original-copy">
        The original stays in your private library so you can adjust or undo these marks later. Shared copies only include the
        covered result.
      </p>
      <div v-if="!confirming" class="notice-actions">
        <button type="button" class="btn danger-outline" :disabled="busy" @click="confirming = true">
          <AppIcon name="trash" :size="16" />
          <span>Remove hidden parts for good</span>
        </button>
        <button type="button" class="btn" @click="emit('dismiss-notice')">Got it</button>
      </div>
      <div v-else class="confirm-box" role="alertdialog" aria-label="Confirm permanent removal">
        <p class="confirm-copy">This replaces the saved original with the covered version and cannot be undone. Are you sure?</p>
        <div class="notice-actions">
          <button type="button" class="btn danger-fill" @click="remove">Yes, remove for good</button>
          <button type="button" class="btn" @click="confirming = false">Cancel</button>
        </div>
      </div>
    </div>
  </section>
</template>

<style scoped>
.redact-panel {
  display: grid;
  gap: var(--gap-3);
  color: var(--ink);
  font-size: var(--text);
}
.group {
  display: grid;
  gap: var(--gap-2);
}
.cover-btn {
  width: 100%;
  justify-content: center;
}
.notice {
  display: flex;
  align-items: flex-start;
  gap: var(--gap-2);
  margin: 0;
  padding: var(--gap-2) 10px;
  border-radius: var(--r-s);
  font-size: var(--text-s);
  line-height: 1.4;
}
.notice :deep(svg) {
  flex: 0 0 auto;
  margin-top: 1px;
}
.notice.honest {
  background: var(--sunken);
  color: var(--muted);
}
.covered {
  margin: 0;
  color: var(--muted);
  font-size: var(--text-s);
  line-height: 1.4;
}
.original-notice {
  display: grid;
  gap: var(--gap-2);
  padding: var(--gap-3);
  border: 1px solid var(--line);
  border-radius: var(--r);
  background: var(--panel);
}
.original-copy,
.confirm-copy {
  margin: 0;
  font-size: var(--text-s);
  line-height: 1.45;
  color: var(--ink);
}
.notice-actions {
  display: flex;
  flex-wrap: wrap;
  gap: var(--gap-2);
}
.confirm-box {
  display: grid;
  gap: var(--gap-2);
  padding: var(--gap-2) 10px;
  border-radius: var(--r-s);
  background: var(--danger-tint);
  color: var(--danger);
}
.confirm-copy {
  color: var(--ink);
}
.danger-outline {
  border-color: var(--danger);
  color: var(--danger);
  background: transparent;
}
.danger-outline:hover:not(:disabled) {
  background: var(--danger-tint);
}
.danger-fill {
  border-color: var(--danger);
  background: var(--danger);
  color: var(--panel);
}
.btn:focus-visible {
  outline: 2px solid var(--focus);
  outline-offset: 2px;
}
</style>
