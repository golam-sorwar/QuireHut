<script setup lang="ts">
import { computed, onBeforeUnmount, ref, shallowRef, watch } from 'vue';
import type { CareAppReview } from '@/bindings/CareAppReview';
import type { CareRelatedReview } from '@/bindings/CareRelatedReview';
import ModalDialog from '@/components/ModalDialog.vue';
import NativeAppIcon from '@/components/system-care/NativeAppIcon.vue';
import RelatedFiles from './RelatedFiles.vue';
import AppIcon from '@/components/AppIcon.vue';
import CacheReview from '@/components/system-care/cleanup/CacheReview.vue';
import { call } from '@/lib/bridge';
import { measured } from '@/lib/system-care/apps/sizes';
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
const manual = computed(() => ['manual', 'finder'].includes(review.value?.method ?? ''));
const files = ref<'reset' | 'related'>();
/** What else belongs to the app, shown before the decision. Nothing of it can be chosen yet. */
const others = shallowRef<CareRelatedReview>();
const action = computed(() =>
  review.value?.method === 'trash'
    ? 'Move to Trash'
    : review.value?.method === 'msi'
      ? 'Open Windows Installer'
      : review.value?.method === 'uninstaller'
        ? 'Start its uninstaller'
        : 'Uninstall Flatpak',
);
const status: Record<string, string> = {
  requested: 'Request sent. Finish any system prompts, then check again.',
  unknown: 'Could not confirm the change. Check with the app manager.',
  present: 'An entry still exists. Finish any pending removal and recheck.',
  absent: 'No matching entry in the checked locations.',
  settings: 'This app needs your system’s app manager. Remove it there, then check again.',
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
  files.value = undefined;
  others.value = undefined;
  working.value = false;
  message.value = '';
  saved.value = false;
  confirmation.value = '';
}
// A finished disk map replaces the context without changing the app under review.
watch(
  [
    () => props.context.visible,
    () => props.context.revision,
    () => props.context.busy,
    () => props.token,
    () => props.name,
    () => props.revealToken,
  ],
  clear,
);
onBeforeUnmount(clear);

async function look(plan: string) {
  try {
    const found = await call('careAppRelated', { plan, reset: true });
    if (review.value?.plan === plan) others.value = found;
  } catch {
    // Without access to these files the app can still be removed, and they stay.
  }
}

async function execute(task: 'review' | 'verify' | 'remove' | 'guide' | 'reset') {
  if (!ready.value || (task === 'remove' && !canSubmit.value)) return;
  const entry = review.value;
  if (task !== 'review' && task !== 'reset' && !entry) return;
  working.value = true;
  const id = ++generation;
  message.value = '';
  try {
    let next: CareAppReview;
    if (task === 'review' || task === 'reset') next = await call('careAppReview', { token: props.token });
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
    if (task === 'reset') {
      if (!next.related) {
        dismiss(next.plan);
        message.value = 'This app has no identifier that proves which files are its own. Use its own settings to reset it.';
        return;
      }
      files.value = 'reset';
    }
    review.value = next;
    if (task === 'review' && next.related) void look(next.plan);
  } catch {
    if (id !== generation) return;
    if (task === 'remove' && entry) {
      review.value = { ...entry, state: 'unknown' };
    } else {
      clear();
      message.value =
        task === 'review' || task === 'reset'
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
    <button
      v-if="!review && context.snapshot?.platform !== 'windows'"
      type="button"
      class="btn quiet"
      :disabled="!ready"
      data-testid="sc-app-reset"
      @click="execute('reset')"
    >
      <AppIcon name="retry" :size="16" />Reset app
    </button>
    <p v-if="message" class="hint" role="alert">{{ message }}</p>
    <RelatedFiles v-if="review && files === 'reset'" :key="review.plan" :plan="review.plan" reset @close="clear" />
    <ModalDialog v-else-if="review?.state === 'ready'" title="Review uninstall" @close="!working && clear()">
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
          Starts the app’s own uninstaller. Check the name, publisher and program above. It can remove shared files and settings,
          and QuireHut cannot undo this. If it needs an administrator, your system’s app manager opens instead.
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
      <div v-if="others?.groups.length && !others.copy" class="others" data-testid="sc-app-others">
        <h4>Its other files stay</h4>
        <ul>
          <li v-for="group in others.groups" :key="group.id">
            <span>{{ group.category }}</span><span class="num">{{ measured(group.bytes, group.partial) }}</span>
          </li>
        </ul>
        <p class="hint">
          When the app is gone, you choose here which of them go to Trash.<template v-if="others.kept.length">
            Folders that other apps may share are never offered.</template
          >
        </p>
      </div>
      <p v-else-if="others?.copy" class="hint">Another copy of this app uses its settings and data, so they stay.</p>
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
          v-if="review.state === 'absent' && review.related && !files"
          type="button"
          class="btn"
          :disabled="!ready"
          data-testid="sc-app-related"
          @click="files = 'related'"
        >
          Review its other files
        </button>
        <button type="button" class="btn quiet" :disabled="!ready" @click="clear">Close review</button>
      </div>
      <RelatedFiles v-if="files === 'related'" :key="review.plan" :plan="review.plan" @close="files = undefined" />
      <CacheReview
        v-if="review.state === 'absent' && review.leftovers"
        :context="context"
        :leftover-plan="review.plan"
        @request="emit('request', $event)"
      />
      <p v-else-if="review.state === 'absent' && !review.related" class="hint">No supported leftover check for this entry.</p>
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
.others {
  display: grid;
  gap: 6px;
  font-size: 14px;
}
.others ul {
  display: grid;
  gap: 4px;
  max-height: 160px;
  margin: 0;
  padding: 0;
  overflow-y: auto;
  list-style: none;
}
.others li {
  display: flex;
  justify-content: space-between;
  gap: 10px;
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
