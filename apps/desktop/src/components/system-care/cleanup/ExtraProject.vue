<script setup lang="ts">
import { computed, onBeforeUnmount, ref, shallowRef, watch } from 'vue';
import type { CarePlan } from '@/bindings/CarePlan';
import AppIcon from '@/components/AppIcon.vue';
import { call } from '@/lib/bridge';
import { bytes, plural } from '@/lib/format';
import type { SystemCareContext } from '@/lib/system-care/contract';
import { useCarePlan } from '@/lib/system-care/sharedPlan';

const props = defineProps<{ context: SystemCareContext }>();
const shared = useCarePlan();
const plan = shallowRef<CarePlan>();
const selected = ref<string[]>([]);
const message = ref('');
const request = ref('');
const ready = computed(() => props.context.visible && !props.context.busy && !!props.context.folder && !!shared);
const inReview = computed(() => shared?.groups.value.some((group) => group.kind === 'project'));
const groups = computed(() => {
  const value = plan.value;
  if (!value) return [];
  return value.sources.flatMap(({ name }) => {
    const files = value.items.filter((item) => item.source === name);
    if (!files.length) return [];
    return [{ name, files, size: files.reduce((sum, item) => sum + item.bytes, 0) }];
  });
});
const chosen = computed(() =>
  groups.value.filter((group) => selected.value.includes(group.name)).flatMap((group) => group.files),
);
function dismiss(value?: CarePlan) {
  if (value?.items.length) void call('careDismiss', { plan: value.plan }).catch(() => {});
}
function reset() {
  const id = request.value;
  request.value = message.value = '';
  selected.value = [];
  dismiss(plan.value);
  plan.value = undefined;
  if (id) void call('cancelSystemCare', { id }).catch(() => {});
}

async function check() {
  const grant = props.context.folder?.grant;
  if (!grant || !ready.value || request.value || inReview.value) return;
  reset();
  const id = crypto.randomUUID();
  request.value = id;
  try {
    const value = await call('careProjectCaches', { id, grant });
    if (request.value !== id) dismiss(value);
    else plan.value = value;
  } catch {
    if (request.value === id) message.value = 'Choose a local project inside your home folder and try again.';
  } finally {
    if (request.value === id) request.value = '';
  }
}
function add() {
  if (!ready.value || !plan.value || !chosen.value.length || !shared || inReview.value) return;
  const ids = chosen.value.map((item) => item.id);
  if (!shared.add('project', plan.value, ids)) {
    message.value = 'Check your current review and protected items first.';
    return;
  }
  // The shared review owns the one-use plan now. Never release it on room navigation.
  plan.value = undefined;
  selected.value = [];
  message.value = '';
  shared.review();
}
watch([() => props.context.tabId, () => props.context.revision, () => props.context.folder?.grant], reset, { flush: 'sync' });
watch(
  () => props.context.visible,
  (shown) => {
    if (!shown && request.value) reset();
  },
  { flush: 'sync' },
);
onBeforeUnmount(reset);
</script>

<template>
  <section class="project" data-testid="sc-project-caches">
    <div class="care-actions">
      <AppIcon name="code" :size="21" />
      <h3 class="grow">Projects at rest</h3>
      <button v-if="request" class="btn" type="button" @click="reset">Cancel</button>
      <button v-else-if="inReview" type="button" class="btn" :disabled="!ready" @click="shared?.review()">
        View current plan
      </button>
      <button v-else type="button" class="btn" :disabled="!ready" data-testid="sc-project-check" @click="check">
        <AppIcon :name="plan ? 'retry' : 'scan'" :size="17" />{{ plan ? 'Check again' : 'Find rebuildable files' }}
      </button>
    </div>
    <p v-if="request || message" role="status">{{ request ? 'Verifying generated files…' : message }}</p>
    <p v-if="!inReview" class="hint">
      Pause builds first. Checks Python bytecode and Rust debug build indexes at least 30 days old.
    </p>
    <template v-if="plan">
      <ul v-if="groups.length" class="care-list" aria-label="Rebuildable files">
        <li v-for="group in groups" :key="group.name">
          <label class="choice">
            <input v-model="selected" type="checkbox" :value="group.name" :disabled="!ready" />
            <span class="grow">{{ group.name }} · {{ plural(group.files.length, 'file') }}</span>
            <span class="num">{{ bytes(group.size) }}</span>
          </label>
        </li>
      </ul>
      <p v-else role="status">No rebuildable files verified here.</p>
      <p v-if="plan.limited || plan.skipped" class="hint">
        {{ plan.limited ? 'Partial check.' : '' }}
        {{ plan.skipped ? plural(plan.skipped, 'item') + ' skipped.' : '' }} Recent, locked and uncertain files stay.
      </p>
      <details>
        <summary>What was checked?</summary>
        <p class="hint">
          Only top-level Python modules with matching source and Cargo debug indexes with matching compiler records.
        </p>
        <ul class="care-list">
          <li v-for="source in plan.sources" :key="source.name">
            <span class="grow">{{ source.name }}</span><span>{{ source.status }}</span>
          </li>
        </ul>
      </details>
      <template v-if="groups.length">
        <p class="hint">
          The next build may be slower. Move to Safety Net first, then move to Trash when ready to free space. A changed project
          can block restore.
        </p>
        <button type="button" class="btn primary" data-testid="sc-project-add" :disabled="!ready || !chosen.length" @click="add">
          <AppIcon name="checklist" :size="17" />Add to review
          <span v-if="chosen.length">{{ bytes(chosen.reduce((sum, item) => sum + item.bytes, 0)) }}</span>
        </button>
      </template>
    </template>
  </section>
</template>

<style scoped>
.project {
  display: grid;
  gap: 10px;
  padding: 14px;
  border-radius: 14px;
  background: var(--tint);
}
.choice {
  display: flex;
  align-items: center;
  gap: 10px;
  width: 100%;
  cursor: pointer;
}
.project > button {
  justify-self: start;
}
</style>
