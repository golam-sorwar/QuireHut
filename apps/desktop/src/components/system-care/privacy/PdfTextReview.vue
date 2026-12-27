<script setup lang="ts">
import { computed, onBeforeUnmount, ref, shallowRef, watch } from 'vue';
import type { SystemCareContext } from '@/lib/system-care/contract';
import AppIcon from '@/components/AppIcon.vue';
import type { SelectionHint } from '@/lib/system-care/privacy/sharing';
import { inspectText, choices, maxMiB, maxPages } from '@/lib/system-care/privacy/pdfText';
import { isRunning, tabs, working } from '@/lib/store';

const props = defineProps<{ context: SystemCareContext; selection?: SelectionHint }>();
const available = computed(
  () => props.context.visible && !props.context.busy && !working.value && !tabs.some((tab) => isRunning(tab)),
);
const pending = ref(false);
const report = shallowRef<Awaited<ReturnType<typeof inspectText>>>();
const failed = ref(false);
let request = 0;
function clear() {
  request++;
  pending.value = false;
  failed.value = false;
  report.value = undefined;
}
watch([available, () => props.context.tabId, () => props.context.revision, () => props.selection], clear, { flush: 'sync' });
onBeforeUnmount(clear);
async function check() {
  if (pending.value || !available.value) return;
  clear();
  const id = request;
  pending.value = true;
  const current = () => id === request && available.value;
  try {
    const next = await inspectText(current, props.selection);
    if (current()) report.value = next;
  } catch {
    if (current()) failed.value = true;
  } finally {
    if (current()) pending.value = false;
  }
}
</script>

<template>
  <section class="care-card" data-testid="sc-private-text">
    <div class="care-actions">
      <AppIcon name="doc" :size="21" />
      <h3 class="grow">Check for personal text</h3>
      <button v-if="pending || failed || report" type="button" class="btn quiet" @click="clear">
        {{ pending ? 'Dismiss' : 'Clear' }}
      </button>
      <button
        type="button"
        class="btn primary"
        data-testid="sc-private-text-pick"
        :disabled="pending || !available"
        @click="check"
      >
        <AppIcon name="search" :size="16" />{{ pending ? 'Checking…' : 'Choose PDF and check text' }}
      </button>
    </div>
    <p class="hint">
      Reads searchable text locally in one PDF you select. Up to {{ maxMiB }} MiB and {{ maxPages }} pages. Only counts appear
      here.
    </p>
    <details>
      <summary>What can it find?</summary>
      <p class="hint">{{ choices.map(([, title]) => title).join(' · ') }}</p>
    </details>
    <p v-if="failed" role="alert">
      Couldn’t complete the check. Choose an unlocked local PDF within the limits{{ selection ? ' that matches this file' : '' }}.
    </p>
    <template v-if="report">
      <p role="status">{{ report.length ? 'Possible matches in searchable text' : 'No matches in the text checked.' }}</p>
      <ul v-if="report.length" class="care-list">
        <li v-for="group in report" :key="group.label">
          <AppIcon name="lock" :size="16" /><span class="grow">{{ group.label }}</span
          ><span class="num">{{ group.count }}</span>
        </li>
      </ul>
      <p class="hint">Review every page. Patterns can miss text and scanned images. Use Redact on a copy before sharing.</p>
    </template>
  </section>
</template>
