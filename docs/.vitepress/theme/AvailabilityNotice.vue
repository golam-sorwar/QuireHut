<script setup>
import { computed } from 'vue'
import { withBase } from 'vitepress'
import { CURRENT_RELEASE, isInCurrentRelease } from './catalog.js'

const props = defineProps({
  min: { type: String, default: '1.3.0' },
  note: { type: String, default: '' }
})

const needsNewerRelease = computed(() => !isInCurrentRelease(props.min))
</script>

<template>
  <aside v-if="needsNewerRelease" class="qh-avail" role="note" aria-label="Release availability">
    <span class="qh-pill qh-pill-upcoming">Requires {{ min }}</span>
    <p>
      Implemented on <code>main</code> for version {{ min }}.
      The current public download is <a :href="withBase('/start.html')">{{ CURRENT_RELEASE }}</a>.
      <template v-if="note"> {{ note }}</template>
    </p>
  </aside>
</template>

<style scoped>
.qh-avail {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px 12px;
  margin: 14px 0 18px;
  padding: 11px 14px;
  border: 1px solid var(--qh-amber-border);
  border-left: 3px solid var(--q-amber);
  border-radius: var(--qh-radius-md);
  background: var(--qh-amber-bg);
  font-size: 13.5px;
  line-height: 1.5;
  color: var(--qh-ink);
}
.qh-avail p {
  margin: 0 !important;
  flex: 1 1 260px;
}
.qh-avail a {
  font-weight: 650;
  color: var(--qh-accent);
}
</style>
