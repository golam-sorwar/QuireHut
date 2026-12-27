<script setup lang="ts">
import { settings } from '@/lib/store';
import { reviewAccess } from '@/lib/system-care/review';
import { computed, inject, onBeforeUnmount, ref, shallowRef, watch } from 'vue';
import type { CareTrash } from '@/bindings/CareTrash';
import type { SystemCareContext } from '@/lib/system-care/contract';
import { call } from '@/lib/bridge';
import { bytes, plural } from '@/lib/format';
import AppIcon from '@/components/AppIcon.vue';

const props = defineProps<{ context: SystemCareContext }>();
const permissions = inject(reviewAccess, null);
const withheld = computed(() => props.context.snapshot?.platform === 'macos' && settings.careProtectedChoice !== true);
const windows = computed(() => props.context.snapshot?.platform === 'windows');
const name = computed(() => (windows.value ? 'Recycle Bin' : 'Trash'));
const result = shallowRef<CareTrash>();
const message = ref('');
const measuring = ref('');
const opening = ref(false);
const enabled = computed(() => props.context.visible && !props.context.busy && !opening.value && !measuring.value);
let epoch = 0;

function reset() {
  epoch++;
  if (measuring.value) void call('cancelSystemCare', { id: measuring.value }).catch(() => {});
  measuring.value = message.value = '';
  opening.value = false;
  result.value = undefined;
}
watch([withheld, () => props.context.visible, () => props.context.tabId, () => props.context.revision], reset, { flush: 'sync' });
onBeforeUnmount(reset);

async function measure() {
  if (withheld.value || !enabled.value) return;
  reset();
  const current = epoch;
  const id = crypto.randomUUID();
  measuring.value = id;
  try {
    const reply = await call('careTrash', { id });
    if (current === epoch) result.value = reply;
  } catch {
    if (current === epoch) message.value = 'Couldn’t read this location. Try the system view.';
  } finally {
    if (current === epoch) measuring.value = '';
  }
}
function stop() {
  reset();
  message.value = 'Check stopped. Nothing changed.';
}
async function open() {
  if (!enabled.value) return;
  opening.value = true;
  const current = epoch;
  message.value = '';
  try {
    await call('careOpenTrash');
    if (current === epoch) message.value = 'Check the system window. Measure again after any changes.';
  } catch {
    if (current === epoch) message.value = 'Couldn’t open ' + name.value + '. Open it in your file manager.';
  } finally {
    if (current === epoch) opening.value = false;
  }
}
</script>
<template>
  <section class="care-card" data-testid="sc-trash">
    <div class="care-actions">
      <span class="symbol"><AppIcon name="trash" :size="22" /></span>
      <div class="grow">
        <h3>{{ name }} on this computer</h3>
        <p v-if="withheld" class="hint">Size checks are off. Open Trash directly or review protected app data in Privacy.</p>
        <p class="hint">
          {{ windows ? 'Local fixed drives only.' : 'Your home folder only. Other drives may have their own trash.' }}
        </p>
      </div>
      <button
        v-if="withheld"
        type="button"
        class="btn"
        :disabled="!enabled || !permissions"
        data-testid="sc-trash-access"
        @click="permissions?.()"
      >
        Review permissions
      </button>
      <button v-else-if="measuring" type="button" class="btn" data-testid="sc-trash-cancel" @click="stop">
        <AppIcon name="pause" :size="16" />Stop check
      </button>
      <button
        v-else
        type="button"
        class="btn"
        :class="{ primary: !result }"
        data-testid="sc-trash-check"
        :disabled="!enabled"
        @click="measure"
      >
        <AppIcon :name="result ? 'retry' : 'scan'" :size="16" />{{ result ? 'Check again' : 'Check size' }}
      </button>
    </div>
    <div role="status" aria-live="polite">
      <p v-if="measuring" class="hint">Checking sizes…</p>
      <p v-else-if="result && !result.volumes.length" class="care-note">No drive could be checked.</p>
      <ul v-else-if="result" class="care-list">
        <li v-for="volume in result.volumes" :key="volume.label">
          <AppIcon :name="volume.partial ? 'info' : 'folder'" :size="18" />
          <div class="grow">
            <h4>{{ volume.label }}</h4>
            <p class="hint">
              {{ volume.items === null ? 'Count unavailable' : plural(volume.items, 'item') }}
              <span v-if="volume.partial"> · {{ volume.bytes === null ? 'Could not check' : 'Partial reading' }}</span>
            </p>
          </div>
          <span class="num" :class="{ 'care-value': volume.bytes !== null }">{{
            volume.bytes === null ? 'Size not known' : bytes(volume.bytes)
          }}</span>
        </li>
      </ul>
      <p v-if="message" class="care-note">{{ message }}</p>
    </div>
    <p v-if="result" class="hint">
      File sizes can differ from space you would regain. Unreadable or linked items may be missing.
    </p>
    <div class="care-actions owner">
      <span class="grow">
        <span class="owner-label"><AppIcon name="shield" :size="16" />Managed elsewhere</span>
        <span class="hint">Review or restore items there. QuireHut never empties {{ name }}.</span>
      </span>
      <button
        type="button"
        class="btn"
        :class="{ primary: !!result }"
        :disabled="!enabled"
        data-testid="sc-trash-open"
        @click="open"
      >
        <AppIcon name="arrow" :size="16" />{{ opening ? 'Opening…' : 'Open ' + name }}
      </button>
    </div>
    <p class="hint">Computer Care Recovery holds separate files. Emptying {{ name }} cannot release them.</p>
  </section>
</template>
<style scoped>
.symbol {
  display: grid;
  place-items: center;
  width: 42px;
  height: 42px;
  color: var(--tint-ink);
  background: var(--tint);
  border-radius: var(--r-l);
}
.grow {
  flex: 1 1 200px;
}
h4 {
  font-weight: 500;
  font-size: 14px;
}
.care-actions.owner {
  padding: 14px;
  background: var(--canvas);
  border-radius: var(--r);
}
.owner-label {
  display: flex;
  align-items: center;
  gap: 6px;
  color: var(--action);
  font-size: 14px;
  margin-bottom: 4px;
}
</style>
