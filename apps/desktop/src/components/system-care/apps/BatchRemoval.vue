<script setup lang="ts">
import { computed, onBeforeUnmount, ref, shallowRef } from 'vue';
import type { CareAppBatchOutcome } from '@/bindings/CareAppBatchOutcome';
import type { CareAppReview } from '@/bindings/CareAppReview';
import ModalDialog from '@/components/ModalDialog.vue';
import { plural } from '@/lib/format';
import { call } from '@/lib/bridge';
/** Only apps that move to Trash, and Flatpaks that keep their data, can go together. */
const props = defineProps<{ apps: { token: string; name: string }[] }>();
const emit = defineEmits<{ close: [] }>();
const MOST = 16;
const picks = ref(new Set<string>());
const query = ref('');
const busy = ref(false);
const reviews = shallowRef<CareAppReview[]>();
const alone = ref<string[]>([]);
const saved = ref(false);
const outcomes = shallowRef<CareAppBatchOutcome[]>();
const error = ref('');
let open = true;
const shown = computed(() => {
  const needle = query.value.trim().toLowerCase();
  return props.apps.filter((app) => !needle || app.name.toLowerCase().includes(needle));
});
function toggle(token: string) {
  const next = new Set(picks.value);
  if (!next.delete(token) && next.size < MOST) next.add(token);
  picks.value = next;
}
function dismiss(list: CareAppReview[]) {
  for (const { plan } of list) void call('careAppDismiss', { plan }).catch(() => {});
}
async function check() {
  busy.value = true;
  const ready: CareAppReview[] = [];
  alone.value = [];
  for (const app of props.apps.filter((a) => picks.value.has(a.token))) {
    try {
      const review = await call('careAppReview', { token: app.token });
      if (review.name === app.name && ['trash', 'flatpak'].includes(review.method)) ready.push(review);
      else {
        dismiss([review]);
        alone.value.push(app.name);
      }
    } catch {
      alone.value.push(app.name);
    }
  }
  if (open) reviews.value = ready;
  else dismiss(ready);
  busy.value = false;
}
async function remove() {
  const list = reviews.value;
  if (!list?.length || !saved.value || busy.value) return;
  busy.value = true;
  try {
    outcomes.value = await call('careAppBatchRemove', { plans: list.map((r) => r.plan), confirmation: 'REMOVE' });
  } catch {
    error.value = 'The apps could not be removed. Check your apps again.';
  }
  dismiss(list);
  reviews.value = undefined;
  busy.value = false;
}
const states: Record<string, string> = {
  requested: 'Request sent',
  unknown: 'Not removed. Close the app and review it on its own',
};
function close() {
  if (!busy.value) emit('close');
}
onBeforeUnmount(() => {
  open = false;
  if (reviews.value) dismiss(reviews.value);
});
</script>
<template>
  <ModalDialog title="Remove several apps" @close="close">
    <div v-if="outcomes || error" role="status" data-testid="sc-batch-results">
      <p v-if="error">{{ error }}</p>
      <ul v-else>
        <li v-for="one in outcomes" :key="one.plan">
          <bdi class="grow">{{ one.name || 'An app' }}</bdi><span>{{ states[one.state] ?? states.unknown }}</span>
        </li>
      </ul>
      <p class="hint">Check your apps again to see what is left. Review an app’s other files from its own page.</p>
    </div>
    <template v-else-if="reviews">
      <template v-if="reviews.length">
        <ul data-testid="sc-batch-list">
          <li v-for="one in reviews" :key="one.plan">
            <span class="grow"
              ><bdi>{{ one.name }}</bdi
              ><small>{{ one.detail }}</small></span
            >
          </li>
        </ul>
        <p class="hint">Settings and documents of these apps stay.</p>
        <label class="line"
          ><input v-model="saved" type="checkbox" :disabled="busy" data-testid="sc-batch-saved" />I closed these apps, saved my
          work and checked my backup.</label
        >
      </template>
      <p v-else>None of these apps can be removed together.</p>
      <p v-if="alone.length" class="hint">
        Remove on their own page: <bdi>{{ alone.join(', ') }}</bdi>
      </p>
    </template>
    <template v-else>
      <p class="hint">Choose up to {{ MOST }} apps. Each one is checked before you confirm.</p>
      <input v-model="query" type="search" class="input" aria-label="Find an app to remove" placeholder="Find an app" />
      <ul class="choices">
        <li v-for="app in shown" :key="app.token">
          <label class="line"
            ><input
              type="checkbox"
              :checked="picks.has(app.token)"
              :disabled="busy || (picks.size >= MOST && !picks.has(app.token))"
              @change="toggle(app.token)"
            /><bdi>{{ app.name }}</bdi></label
          >
        </li>
      </ul>
    </template>
    <div class="actions">
      <button type="button" class="btn" :disabled="busy" @click="close">{{ outcomes || error ? 'Done' : 'Cancel' }}</button>
      <button
        v-if="!reviews && !outcomes && !error"
        type="button"
        class="btn primary"
        :disabled="busy || !picks.size"
        data-testid="sc-batch-check"
        @click="check"
      >
        {{ busy ? 'Checking…' : `Check ${plural(picks.size, 'app')}` }}
      </button>
      <button
        v-else-if="reviews?.length"
        type="button"
        class="btn danger"
        :disabled="busy || !saved"
        data-testid="sc-batch-remove"
        @click="remove"
      >
        Remove {{ plural(reviews.length, 'app') }}
      </button>
    </div>
  </ModalDialog>
</template>
<style scoped>
ul {
  display: grid;
  gap: 6px;
  margin: 0;
  padding: 0;
  list-style: none;
}
.choices {
  max-height: 280px;
  overflow: auto;
}
li,
.line {
  display: flex;
  align-items: center;
  gap: 10px;
  min-height: 34px;
  min-width: 0;
}
.line {
  width: 100%;
}
.line input {
  flex: none;
  accent-color: var(--action);
}
.grow {
  min-width: 0;
  overflow-wrap: anywhere;
}
small {
  display: block;
  color: var(--muted);
}
</style>
