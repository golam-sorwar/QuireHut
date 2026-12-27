<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue';
import type { Grant } from '@/bindings/Grant';
import type { TransferPlan } from '@/bindings/TransferPlan';
import type { TransferRequest } from '@/bindings/TransferRequest';
import type { SystemCareContext } from '@/lib/system-care/contract';
import { call } from '@/lib/bridge';
import { bytes, plural } from '@/lib/format';
import { openTransfer } from '@/lib/store';
import { outcome, over, progress, refreshTransfers, stateName, transfers } from '@/lib/transfers';
import CareIcon from '../CareIcon.vue';

const props = defineProps<{ context: SystemCareContext; expected?: { files: number; bytes: number } }>();
const from = ref<Grant>();
const to = ref<Grant>();
const plan = ref<TransferPlan>();
const job = ref('');
const transfer = computed(() => transfers.get(job.value));
const verified = computed(() => {
  const t = transfer.value;
  return !!t && t.state === 'completed' && !t.failed && !t.skipped && !t.leftOut && t.done === t.files && t.files > 0;
});
const busy = ref('');
const message = ref('');
const locked = computed(() => props.context.busy || !props.context.visible || !!busy.value);
const mismatch = computed(
  () => props.expected && plan.value && (plan.value.files !== props.expected.files || plan.value.bytes !== props.expected.bytes),
);
const short = computed(() => plan.value && plan.value.free !== null && plan.value.needed > plan.value.free);
const request = computed<TransferRequest | undefined>(() =>
  from.value && to.value
    ? { from: from.value.grant, to: to.value.grant, conflict: 'skip', remove: false, hidden: false }
    : undefined,
);
let serial = 0;

function reset() {
  serial++;
  busy.value = message.value = job.value = '';
  from.value = to.value = plan.value = undefined;
}
watch([() => props.context.visible, () => props.context.tabId], reset);
onBeforeUnmount(reset);

async function choose(source: boolean) {
  if (locked.value || job.value) return;
  const ticket = serial;
  message.value = '';
  busy.value = 'Waiting for your choice…';
  try {
    const grant = source ? await call('pickTransfer', { folder: false }) : await call('pickFolder');
    if (ticket !== serial || !grant) return;
    plan.value = undefined;
    if (source) from.value = grant;
    else to.value = grant;
    const r = request.value;
    if (!r) return;
    busy.value = 'Checking space and names…';
    const result = await call('planTransfer', { request: r });
    if (ticket === serial) plan.value = result;
  } catch {
    if (ticket === serial) message.value = 'Could not check these locations. Choose the files and a different folder.';
  } finally {
    if (ticket === serial) busy.value = '';
  }
}

async function start() {
  const prior = plan.value;
  const r = request.value;
  if (locked.value || job.value || mismatch.value || !prior?.files || !r || short.value) return;
  const ticket = serial;
  busy.value = 'Rechecking space and names…';
  message.value = '';
  try {
    const p = await call('planTransfer', { request: r });
    if (ticket !== serial) return;
    plan.value = p;
    if (
      (['files', 'bytes', 'needed', 'taken', 'present', 'leftOutCount'] as const).some((k) => p[k] !== prior[k]) ||
      short.value
    ) {
      message.value = 'The selection or destination changed. Review the updated totals.';
      return;
    }
    if (!props.context.visible || props.context.busy) return;
    busy.value = 'Starting the copy…';
    const id = await call('startTransfer', { request: r });
    if (ticket === serial) {
      job.value = id;
      from.value = to.value = plan.value = undefined;
    }
    // A reply from the Jobs panel is not required for the transfer to have started.
    await refreshTransfers().catch(() => undefined);
  } catch {
    if (ticket === serial) {
      plan.value = undefined;
      message.value = 'Could not confirm the copy. Check Jobs before choosing the files again.';
    }
  } finally {
    if (ticket === serial) busy.value = '';
  }
}
</script>
<template>
  <section class="migration" aria-label="Copy to a new computer">
    <template v-if="!job">
      <p>Pick files, then a folder on your other drive. Originals stay in place. Every new copy is read back and checked.</p>
      <div class="ends">
        <button :disabled="locked" @click="choose(true)">
          <CareIcon name="folder" /><span
            >Choose files<bdi v-if="from">{{ from.name }}</bdi></span
          >
        </button>
        <button :disabled="locked || !from" @click="choose(false)">
          <CareIcon name="space" /><span
            >Choose destination<bdi v-if="to">{{ to.name }}</bdi></span
          >
        </button>
      </div>
      <template v-if="plan">
        <p>
          {{ plural(plan.files, 'file') }} · {{ bytes(plan.bytes) }} · {{ bytes(plan.needed) }} needed ·
          {{ plan.free === null ? 'Free space unknown' : bytes(plan.free) + ' available' }}
        </p>
        <p v-if="plan.taken || plan.present || plan.leftOutCount">
          {{ plan.taken + plan.present }} names already there · {{ plan.leftOutCount }} left out
        </p>
        <p v-if="mismatch" role="alert">Choose the same number of files and total size as your selection.</p>
        <p v-if="short" role="alert">This folder needs more space.</p>
        <p v-else-if="!plan.files">No files to copy.</p>
        <p>Existing names are skipped. Hidden files and links are left out.</p>
        <button class="primary" :disabled="locked || !!short || !!mismatch || !plan.files" @click="start">Copy and verify</button>
      </template>
      <button v-if="from" :disabled="locked" @click="reset">Clear choices</button>
    </template>
    <template v-else>
      <p v-if="transfer" role="status">
        {{ stateName(transfer) }} · {{ over(transfer.state) ? outcome(transfer) : progress(transfer) }}
      </p>
      <p v-else>Copy submitted. Check Jobs for progress.</p>
      <progress
        v-if="transfer && !over(transfer.state)"
        aria-label="Files processed"
        :value="transfer.done"
        :max="Math.max(1, transfer.files)"
      />
      <p v-if="verified">
        Keep the originals here? Open your copies on the other computer before deciding. Originals stay until you change them
        yourself.
      </p>
      <p v-else-if="transfer && over(transfer.state)">Check any skipped or unfinished files. All originals stay in place.</p>
      <button class="primary" :disabled="locked" @click="openTransfer(job)">Show file list and controls</button>
      <button v-if="transfer && over(transfer.state)" :disabled="locked" @click="reset">
        {{ verified ? 'Keep originals' : 'Done' }}
      </button>
    </template>
    <p v-if="busy || message" role="status">{{ busy || message }}</p>
  </section>
</template>
<style scoped>
.migration {
  display: flex;
  flex-direction: column;
  align-items: flex-start;
  gap: 12px;
  width: 100%;
  min-width: 0;
}
.ends {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 10px;
  width: 100%;
}
button {
  border: 1px solid #ffffff85;
  border-radius: 14px;
  padding: 10px 12px;
  font: inherit;
  color: white;
}
.ends button {
  display: flex;
  align-items: center;
  gap: 10px;
  text-align: start;
  min-width: 0;
  flex-wrap: wrap;
  background: #ffffff14;
}
button:hover:not(:disabled) {
  background: #ffffff30;
}
button.primary,
button.primary:hover:not(:disabled) {
  background: white;
  color: #043853;
}
button:disabled {
  opacity: 0.55;
}
.care-object {
  width: clamp(38px, 6cqw, 88px);
}
span {
  flex: 1;
  min-width: 0;
  overflow-wrap: anywhere;
}
bdi {
  display: block;
  color: #ceffff;
  font-size: 0.92em;
}
p {
  color: white;
  margin: 0;
}
progress {
  width: 100%;
  accent-color: #77ffce;
}
</style>
