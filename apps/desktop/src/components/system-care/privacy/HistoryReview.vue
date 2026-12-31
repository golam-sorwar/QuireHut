<script setup lang="ts">
import { computed, onBeforeUnmount, ref, shallowRef, watch } from 'vue';
import type { CareHistoryReview } from '@/bindings/CareHistoryReview';
import AppIcon from '@/components/AppIcon.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import { call } from '@/lib/bridge';
import { plural } from '@/lib/format';
import { leaveTabsOut, listTabsAgain, refreshHistory, settings } from '@/lib/store';
import type { SystemCareContext } from '@/lib/system-care/contract';

const props = defineProps<{ context: SystemCareContext }>();
const reading = shallowRef<CareHistoryReview | null>(null);
const pending = ref(false);
const confirmation = ref<'clear' | 'release' | null>(null);
const message = ref('');
const error = ref('');
const enabled = computed(
  () => props.context.visible && !props.context.busy && props.context.snapshot?.keepRecents && settings.keepRecents,
);
const clearable = computed(() => !!reading.value?.token && reading.value.count > 0 && reading.value.restorable === 0);
const canUndo = computed(() => !!reading.value?.token && reading.value.restorable > 0);
let revision = 0;

function reset() {
  revision++;
  reading.value = null;
  confirmation.value = null;
  message.value = error.value = '';
  pending.value = false;
}

async function act(action: 'preview' | 'clear' | 'undo' | 'release') {
  if (pending.value || !enabled.value) return;
  if (action === 'clear' && (!clearable.value || confirmation.value !== 'clear')) return;
  if (action === 'release' && (!canUndo.value || confirmation.value !== 'release')) return;
  if (action === 'undo' && !canUndo.value) return;
  const id = ++revision;
  const token = reading.value?.token;
  pending.value = true;
  confirmation.value = null;
  error.value = message.value = '';
  try {
    const result = await call('careHistory', action === 'preview' ? { action } : { action, token });
    if (action === 'clear') leaveTabsOut();
    if (action === 'undo') void listTabsAgain();
    // The History view must reflect a finished change even when this panel has since closed.
    if (action === 'clear' || action === 'undo') await refreshHistory();
    if (id !== revision) return;
    reading.value = result;
    if (action === 'clear') message.value = 'Recent list cleared. Your files stay in place.';
    if (action === 'undo') message.value = 'History restored. Newer entries keep their place.';
    if (action === 'release') message.value = 'Undo copy discarded. Your current list is unchanged.';
  } catch {
    if (id !== revision) return;
    reading.value = null;
    error.value = 'Could not verify the list. It may have changed or reached its limit. Check again before continuing.';
  } finally {
    if (id === revision) pending.value = false;
  }
}

watch([enabled, () => props.context.tabId, () => props.context.revision], reset);
watch(
  () => enabled.value && props.context.guidedTask === 'recent',
  (auto) => {
    if (auto) void act('preview');
  },
  { immediate: true },
);
onBeforeUnmount(reset);
</script>

<template>
  <section class="care-card">
    <div class="care-actions">
      <AppIcon name="history" :size="19" />
      <h3 class="grow">QuireHut history</h3>
      <button
        v-if="enabled"
        type="button"
        class="btn primary"
        :disabled="pending"
        data-testid="sc-history-preview"
        @click="act('preview')"
      >
        <AppIcon name="history" :size="17" />{{ pending ? 'Checking…' : reading ? 'Check again' : 'Review recent list' }}
      </button>
    </div>
    <p v-if="context.busy" class="hint">Checking your settings…</p>
    <p v-else-if="!context.snapshot" class="hint">Refresh to check your recent files setting.</p>
    <p v-else-if="!enabled" class="hint">Recent files are turned off. Existing entries have not been checked.</p>
    <p v-else-if="!reading" class="hint">Check how many entries you have. Clearing the list keeps your files in place.</p>
  </section>
  <div v-if="reading || error || message" class="care-card history-review">
    <div v-if="reading" class="care-actions">
      <AppIcon name="history" :size="20" />
      <h3 class="grow" role="status">Existing entries · {{ reading.count.toLocaleString() }}</h3>
      <button
        v-if="clearable"
        type="button"
        class="btn"
        :disabled="pending"
        data-testid="sc-history-clear"
        @click="confirmation = 'clear'"
      >
        <AppIcon name="trash" :size="16" /> Clear list…
      </button>
      <template v-if="canUndo">
        <button type="button" class="btn primary" :disabled="pending" data-testid="sc-history-undo" @click="act('undo')">
          <AppIcon name="undo" :size="16" /> Undo clear
        </button>
        <button type="button" class="btn" :disabled="pending" data-testid="sc-history-release" @click="confirmation = 'release'">
          <AppIcon name="trash" :size="16" />Discard undo…
        </button>
      </template>
    </div>
    <p v-if="message" role="status">{{ message }}</p>
    <p v-if="error" role="alert" class="care-note">{{ error }}</p>
    <p v-if="reading && canUndo" class="hint">
      {{ plural(reading.restorable, 'entry', 'entries') }} held in memory for undo. Restore before quitting. Turning history off
      or removing entries in History also ends undo. Newer entries are kept.
    </p>
    <p v-else-if="clearable" class="hint">The list of tabs from your last day is cleared too. Your files stay in place.</p>
    <ModalDialog
      v-if="confirmation && reading && enabled"
      :title="confirmation === 'clear' ? 'Clear recent files from the list?' : 'Discard the undo copy?'"
      @close="confirmation = null"
    >
      <p v-if="confirmation === 'clear'">
        Remove {{ plural(reading.count, 'entry', 'entries') }} from QuireHut history, and the list of tabs from your last day. No
        files will be deleted. Both stay in memory until you quit, discard or restore them, turn history off or remove entries in
        History.
      </p>
      <p v-else>
        This permanently discards the undo copy of {{ plural(reading.restorable, 'entry', 'entries') }}. The current list and your
        files stay in place.
      </p>
      <div class="actions">
        <button type="button" class="btn" data-testid="sc-history-cancel" @click="confirmation = null">Cancel</button>
        <button type="button" class="btn primary" data-testid="sc-history-confirm" @click="confirmation && act(confirmation)">
          {{ confirmation === 'clear' ? 'Clear list' : 'Discard undo' }}
        </button>
      </div>
    </ModalDialog>
  </div>
</template>

<style scoped>
.history-review h3 {
  font-weight: 550;
}
.history-review .care-actions > svg {
  color: var(--action);
}
</style>
