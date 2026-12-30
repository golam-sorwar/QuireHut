<script setup lang="ts">
import { computed, onBeforeUnmount, ref, shallowRef, watch } from 'vue';
import type { CareAppReview } from '@/bindings/CareAppReview';
import type { CareRelatedReview } from '@/bindings/CareRelatedReview';
import { bytes } from '@/lib/format';
import ModalDialog from '@/components/ModalDialog.vue';
import NativeAppIcon from '@/components/system-care/NativeAppIcon.vue';
import AppIcon from '@/components/AppIcon.vue';
import CacheReview from '@/components/system-care/cleanup/CacheReview.vue';
import { call } from '@/lib/bridge';
import type { SystemCareContext, SystemCareRequest } from '@/lib/system-care/contract';

const props = defineProps<{ context: SystemCareContext; token: string; name: string; revealToken?: string }>();
const emit = defineEmits<{ request: [request: SystemCareRequest] }>();
const review = shallowRef<CareAppReview | null>(null);
const working = ref(false);
const message = ref('');
const confirmation = ref('');
const saved = ref(false);
const ready = computed(() => props.context.visible && !props.context.busy && !working.value);
const canSubmit = computed(
  () =>
    ready.value &&
    saved.value &&
    (review.value?.method === 'trash' || confirmation.value === props.name) &&
    review.value?.state === 'ready' &&
    ['msi', 'flatpak', 'trash', 'uninstaller'].includes(review.value.method),
);
const manual = computed(() => review.value?.method === 'manual' || review.value?.method === 'finder');
const action = computed(() =>
  review.value?.method === 'trash'
    ? 'Move to Trash'
    : review.value?.method === 'msi'
      ? 'Open Windows Installer'
      : review.value?.method === 'uninstaller'
        ? 'Start app uninstaller'
        : 'Uninstall Flatpak',
);
const related = shallowRef<CareRelatedReview | null>(null);
const relatedPicks = ref<string[]>([]);
const relatedStatus = ref('');
async function loadRelated(reset: boolean) {
  const ownerId = review.value?.ownerId;
  if (!ownerId || working.value) return;
  working.value = true;
  relatedStatus.value = '';
  try {
    const found = await call('careAppRelated', { appName: props.name, ownerId, reset });
    related.value = found;
    relatedPicks.value = found.groups.filter((g) => g.selected).map((g) => g.id);
  } catch {
    relatedStatus.value = 'Could not read related files for this app.';
  } finally {
    working.value = false;
  }
}
function toggleRelated(id: string) {
  relatedPicks.value = relatedPicks.value.includes(id) ? relatedPicks.value.filter((x) => x !== id) : [...relatedPicks.value, id];
}
async function trashRelated() {
  if (!related.value || !relatedPicks.value.length || working.value) return;
  working.value = true;
  relatedStatus.value = '';
  try {
    const res = await call('careAppTrashRelated', { plan: related.value.plan, items: relatedPicks.value });
    const trashed = res.filter((r) => r.status === 'trashed').length;
    relatedStatus.value =
      trashed > 0
        ? `Moved ${trashed} related item(s) to Trash. Space comes back when you empty Trash.`
        : 'No related files moved. Close the app and check again.';
    related.value = null;
    relatedPicks.value = [];
  } catch {
    relatedStatus.value = 'Close the app first, then check related files again.';
  } finally {
    working.value = false;
  }
}
const status: Record<string, string> = {
  requested: 'Request sent. Finish any system prompts, then check again.',
  unknown: 'Could not confirm the change. Check with the app manager.',
  present: 'An entry still exists. Finish any pending removal and recheck.',
  absent: 'No matching entry in the checked locations.',
  guided: 'Use the app manager to finish, then check again.',
};
let generation = 0;
function dismiss(plan: string) {
  void call('careAppDismiss', { plan }).catch(() => {});
}
function clear() {
  generation++;
  if (review.value) dismiss(review.value.plan);
  review.value = null;
  working.value = false;
  message.value = '';
  saved.value = false;
  confirmation.value = '';
}
watch(() => [props.context.visible, props.context.revision, props.token, props.name, props.revealToken] as const, clear);
onBeforeUnmount(clear);

async function execute(task: 'review' | 'verify' | 'remove' | 'guide') {
  if (!ready.value || (task === 'remove' && !canSubmit.value)) return;
  const entry = review.value;
  if (task !== 'review' && !entry) return;
  working.value = true;
  const id = ++generation;
  message.value = '';
  try {
    let next: CareAppReview;
    if (task === 'review') next = await call('careAppReview', { token: props.token });
    else if (task === 'guide' && entry) {
      if (props.revealToken) await call('careAppReveal', { token: props.revealToken });
      else if (props.context.snapshot?.platform !== 'linux') await call('careManage', { startup: false });
      next = { ...entry, state: 'guided' };
    } else if (task === 'remove' && entry)
      next = await call('careAppRemove', {
        plan: entry.plan,
        confirmation: entry.method === 'trash' ? entry.name : confirmation.value,
      });
    else if (entry) next = await call('careAppVerify', { plan: entry.plan });
    else return;
    if (id !== generation || !props.context.visible || next.name !== props.name || (entry && next.plan !== entry.plan)) {
      dismiss(next.plan);
      if (id === generation) message.value = 'The selection changed. Review local apps again.';
      return;
    }
    review.value = next;
  } catch {
    if (id !== generation) return;
    if (task === 'remove' && entry) {
      review.value = { ...entry, state: 'unknown' };
    } else {
      clear();
      message.value =
        task === 'review'
          ? 'This entry cannot be identified safely. Check the app manager.'
          : 'The check is unavailable. Review local apps again.';
    }
  } finally {
    if (id === generation) {
      working.value = false;
      confirmation.value = '';
      saved.value = false;
    }
  }
}
</script>
<template>
  <div class="removal">
    <button
      v-if="!review || review.state === 'ready'"
      type="button"
      class="btn"
      :disabled="!ready"
      data-testid="sc-app-review"
      @click="execute('review')"
    >
      <AppIcon name="trash" :size="17" />Review uninstall
    </button>
    <p v-if="message" class="hint" role="alert">{{ message }}</p>
    <ModalDialog v-if="review?.state === 'ready'" title="Review uninstall" @close="!working && clear()">
      <div class="package">
        <span><NativeAppIcon :token="token" :name="review.name" :size="36" /></span>
        <div>
          <h3>
            <bdi>{{ review.name }}</bdi>
          </h3>
          <p>{{ review.detail }}</p>
        </div>
      </div>
      <template v-if="manual">
        <p v-if="props.revealToken">
          Use this app’s own uninstaller or your system’s app manager. Keep settings and shared files.
        </p>
        <p v-else>Use your system’s app manager to remove this app. Keep settings and shared files.</p>
        <p class="hint">Return here to check the entry and review supported leftovers.</p>
      </template>
      <template v-else>
        <p v-if="review.method === 'trash'">
          Only this app bundle moves to Trash. To restore it, choose Put Back in Finder before emptying Trash.
        </p>
        <p v-else-if="review.method === 'uninstaller'">
          Starts this app’s verified uninstaller directly with no silent flags. Confirm the name, publisher and program path above
          before continuing.
        </p>
        <p v-else-if="review.method === 'msi'">
          Windows Installer asks before uninstalling. It may affect shared files, other accounts and settings. QuireHut cannot
          undo this.
        </p>
        <p v-else>
          Removes this account’s Flatpak. App data and local package objects stay. Reinstall through Flatpak to use it again.
          QuireHut cannot undo this.
        </p>
        <label class="safety"
          ><input type="checkbox" v-model="saved" :disabled="working" data-testid="sc-app-saved" />I closed the app, saved my work
          and checked my backup.</label
        >
        <label v-if="review.method !== 'trash'" class="typed"
          >Type the app name to continue
          <input
            class="input"
            v-model="confirmation"
            :disabled="working"
            :maxlength="160"
            autocomplete="off"
            spellcheck="false"
            data-testid="sc-app-confirmation"
          />
        </label>
      </template>
      <div class="actions">
        <button type="button" class="btn" :disabled="working" autofocus @click="clear">Cancel</button>
        <button
          v-if="manual"
          type="button"
          class="btn primary"
          :disabled="!ready"
          data-testid="sc-app-guide"
          @click="execute('guide')"
        >
          <AppIcon name="arrow" :size="16" />{{
            props.revealToken
              ? context.snapshot?.platform === 'macos'
                ? 'Show in Finder'
                : 'Show app folder'
              : context.snapshot?.platform === 'linux'
                ? 'Continue manually'
                : 'Open app manager'
          }}
        </button>
        <button
          v-else
          type="button"
          class="btn danger"
          :disabled="!canSubmit"
          data-testid="sc-app-submit"
          @click="execute('remove')"
        >
          <AppIcon name="trash" :size="16" />{{ action }}
        </button>
      </div>
    </ModalDialog>
    <template v-else-if="review">
      <div class="outcome" role="status">
        <AppIcon :name="review.state === 'absent' ? 'check' : 'info'" :size="18" />{{ status[review.state] }}
      </div>
      <div class="care-actions">
        <button
          v-if="review.state !== 'absent'"
          type="button"
          class="btn primary"
          :disabled="!ready"
          data-testid="sc-app-verify"
          @click="execute('verify')"
        >
          <AppIcon name="retry" :size="16" />Verify removal
        </button>
        <button
          v-if="review.ownerId && !related"
          type="button"
          class="btn"
          :disabled="!ready"
          data-testid="sc-app-related"
          @click="loadRelated(false)"
        >
          Review related files
        </button>
        <button
          v-if="review.ownerId && review.state !== 'absent' && !related"
          type="button"
          class="btn"
          :disabled="!ready"
          data-testid="sc-app-reset"
          @click="loadRelated(true)"
        >
          Reset app settings
        </button>
        <button type="button" class="btn quiet" :disabled="!ready" @click="clear">Close review</button>
      </div>
      <p v-if="relatedStatus" class="hint" role="status">{{ relatedStatus }}</p>
      <div v-if="related" class="package" data-testid="sc-related-panel">
        <div>
          <h4>{{ related.warning ? 'Reset ' + related.appName : 'Related files for ' + related.appName }}</h4>
          <p v-if="related.warning" class="hint">{{ related.warning }}</p>
          <p v-if="related.preservedShared.length" class="hint">
            Kept shared containers used by other apps: {{ related.preservedShared.join(', ') }}
          </p>
          <ul v-if="related.groups.length" class="care-list">
            <li v-for="g in related.groups" :key="g.id">
              <label class="row">
                <input type="checkbox" :checked="relatedPicks.includes(g.id)" :disabled="working" @change="toggleRelated(g.id)" />
                <span
                  >{{ g.category }} · <bdi>{{ g.name }}</bdi> ({{ bytes(g.bytes) }})</span
                >
              </label>
            </li>
          </ul>
          <p v-else class="hint">No related files found for {{ related.ownerId }}.</p>
          <div class="care-actions">
            <button
              v-if="related.groups.length"
              type="button"
              class="btn danger"
              :disabled="working || !relatedPicks.length"
              data-testid="sc-related-trash"
              @click="trashRelated"
            >
              Move selected to Trash
            </button>
            <button type="button" class="btn quiet" :disabled="working" @click="related = null">Close</button>
          </div>
        </div>
      </div>
      <CacheReview
        v-if="review.state === 'absent' && review.leftovers"
        :context="context"
        :leftover-plan="review.plan"
        @request="emit('request', $event)"
      />
      <p v-else-if="review.state === 'absent'" class="hint">No supported leftover check for this entry.</p>
    </template>
  </div>
</template>
<style scoped>
.removal {
  display: grid;
  gap: 8px;
  justify-items: start;
  min-width: 0;
}
.package,
.safety,
.outcome {
  display: flex;
  align-items: center;
  gap: 10px;
}
.package {
  padding: 14px;
  background: var(--tint);
  border-radius: var(--r-l);
  overflow-wrap: anywhere;
}
.package span {
  background: var(--panel);
  color: var(--action);
  border-radius: var(--r);
  padding: 10px;
  display: grid;
  place-items: center;
}
.package h3 {
  font: 500 19px/1.3 var(--display);
}
.package p {
  color: var(--muted);
  font-size: 13px;
}
.typed {
  display: grid;
  gap: 6px;
  min-width: 0;
}
.safety,
.typed,
.outcome {
  line-height: 1.45;
  font-size: 14px;
}
.safety input {
  flex: none;
  accent-color: var(--action);
}
.outcome {
  color: var(--tint-ink);
}
.removal :deep(.care-card) {
  width: 100%;
  min-width: 0;
}
</style>
