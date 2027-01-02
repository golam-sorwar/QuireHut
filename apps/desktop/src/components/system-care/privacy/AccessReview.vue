<script setup lang="ts">
import { computed, inject, ref, watch, onMounted, onBeforeUnmount } from 'vue';
import CareIcon from '../CareIcon.vue';
import { call } from '@/lib/bridge';
import { copyText } from '@/lib/clipboard';
import { settings, saveSettings, savingSettings } from '@/lib/store';
import { initialAccess } from '@/lib/system-care/review';
import {
  permissions,
  readings,
  statusLabels,
  statusFor,
  explanation,
  macSteps,
  type Scope,
  type Evidence,
  type Permission,
} from '@/lib/system-care/privacy/permissions';
const props = defineProps<{ platform?: string; busy?: boolean }>();
defineEmits<{ choose: [] }>();
const active = ref<Permission>(inject(initialAccess, null)?.() ?? 'folders');
const current = computed(() => permissions.find((row) => row.id === active.value) ?? permissions[0]);
const info = computed(() => explanation(active.value, props.platform));
const mac = computed(() => props.platform === 'macos');
const scope = computed<Scope | null>(() =>
  mac.value && (active.value === 'folders' || active.value === 'protected') ? active.value : null,
);
const choice = (key: Scope) => (key === 'protected' ? settings.careProtectedChoice : settings.careFolderChoice);
const opted = computed(() => (scope.value ? choice(scope.value) : undefined));
const evidence = ref<Record<Scope, Evidence[]>>({ folders: [], protected: [] });
const version = ref<string>();
const status = (id: Permission) =>
  statusFor(id, props.platform, id === 'folders' || id === 'protected' ? evidence.value[id] : [], version.value);
function label(id: Permission) {
  if (mac.value && (id === 'folders' || id === 'protected') && choice(id) === false) return 'Checks off';
  if (mac.value && (id === 'folders' || id === 'protected') && evidence.value[id].length && status(id) === 'unknown')
    return 'Access unknown';
  return statusLabels[status(id)];
}
const places = computed(() => (scope.value ? readings(scope.value, evidence.value[scope.value]) : []));
const denied = computed(() => places.value.some((row) => row.status === 'blocked' || row.status === 'partial'));
const accessNotes = {
  allowed: 'This location was readable at the last check.',
  blocked: 'The system denied access. Leave it out or review this permission.',
  partial: 'Only some folders could be read. The rest stay out of the results.',
  missing: 'Folder not found. Its permission is unknown.',
  unknown: 'Access could not be verified. Leave it out or check again.',
  unused: '',
};
const message = ref('');
const asking = ref(false);
const pending = ref(false);
const disabled = computed(() => pending.value || !!savingSettings.value || !!props.busy);
const address = 'github.com/golam-sorwar/QuireHut';
const copyMessage = ref('');
let generation = 0;
let awaiting: Scope | null = null;
let returned = false;
function clear() {
  generation++;
  awaiting = null;
  returned = false;
  asking.value = false;
  pending.value = false;
  message.value = '';
}
watch(active, clear, { flush: 'sync' });
watch(
  () => props.platform,
  () => {
    clear();
    active.value = 'folders';
    version.value = undefined;
    evidence.value = { folders: [], protected: [] };
  },
  { flush: 'sync' },
);
for (const key of ['folders', 'protected'] as const) {
  watch(
    () => choice(key),
    (value) => {
      evidence.value[key] = [];
      if (value !== true && key === scope.value) clear();
    },
    { flush: 'sync' },
  );
}
async function inspect(key: Scope | null) {
  if (!key || scope.value !== key || choice(key) !== true || disabled.value) return;
  const token = ++generation;
  const previously = readings(key, evidence.value[key]);
  evidence.value[key] = [];
  awaiting = null;
  message.value = 'Checking access…';
  pending.value = true;
  try {
    const result = await call('careAccess', { protected: key === 'protected' });
    if (token !== generation) return;
    if (choice(key) !== true || savingSettings.value) {
      message.value = 'Access changed. Check again when ready.';
      return;
    }
    evidence.value[key] = Array.isArray(result) ? result : [];
    const lost = places.value.some((row, i) => row.status === 'blocked' && previously[i]?.status === 'allowed');
    message.value = lost
      ? 'Your Mac no longer allows this access. Allow it again, or leave it.'
      : places.value.some((row) => row.status === 'blocked')
        ? "Your Mac didn't let us look here."
        : places.value.some((row) => row.status === 'missing')
          ? 'A folder was missing. Its permission is unknown.'
          : status(key) === 'allowed'
            ? 'Access checked. Nothing changed.'
            : 'Some access could not be verified.';
  } catch {
    if (token === generation) message.value = 'Couldn’t check access. You can try again.';
  } finally {
    if (token === generation) pending.value = false;
  }
}
async function consent(yes: boolean) {
  const key = scope.value;
  if (!key || disabled.value) return;
  asking.value = false;
  const token = generation;
  await saveSettings(key === 'protected' ? { careProtectedChoice: yes } : { careFolderChoice: yes });
  if (key !== scope.value || (yes && token !== generation)) return;
  if (choice(key) !== yes || savingSettings.value) {
    message.value = 'Couldn’t save this choice. Try again.';
    return;
  }
  if (yes) await inspect(key);
  else message.value = "OK. We'll show everything else.";
}
function focus() {
  if (!awaiting) return;
  if (pending.value) {
    returned = true;
    return;
  }
  const key = awaiting;
  awaiting = null;
  if (!disabled.value) void inspect(key);
  else {
    evidence.value[key] = [];
    message.value = 'Check again when the current job finishes.';
  }
}
onMounted(() => window.addEventListener('focus', focus));
onBeforeUnmount(() => {
  clear();
  window.removeEventListener('focus', focus);
});
async function openSettings() {
  if (disabled.value || (scope.value && opted.value !== true)) return;
  const key = scope.value;
  const token = ++generation;
  pending.value = true;
  returned = false;
  message.value = '';
  awaiting = key;
  try {
    if (key === 'protected') await call('careAccessSettings');
    else if (key === 'folders' || (mac.value && active.value === 'drives')) await call('careFolderSettings');
    else if (props.platform === 'windows' && active.value === 'protected') await call('careStorageSettings');
    else await call('carePrivacySettings');
    if (token === generation) message.value = key ? 'Return here to check access again.' : 'Review the setting on your computer.';
  } catch {
    if (token === generation) {
      awaiting = null;
      message.value = 'Couldn’t open settings. Follow the directions above.';
    }
  } finally {
    if (token === generation) {
      pending.value = false;
      if (returned) focus();
    }
  }
}
async function directions(event: Event) {
  if (!(event.target as HTMLDetailsElement).open || !mac.value || version.value) return;
  const token = generation;
  try {
    const device = await call('careDevice');
    if (token === generation && device.platform === 'macos') version.value = device.osVersion ?? undefined;
  } catch {
    /* General directions still work without a version. */
  }
}
async function copy() {
  copyMessage.value = (await copyText(address).catch(() => false)) ? 'Address copied.' : 'Select the address to copy it.';
}
</script>
<template>
  <section class="permissions" aria-label="Computer Care permissions" data-testid="sc-permissions">
    <div class="split">
      <div class="places" role="group" aria-label="Permissions">
        <button
          v-for="row in permissions"
          :key="row.id"
          type="button"
          class="place"
          :aria-pressed="active === row.id"
          :disabled="pending || !!savingSettings"
          :data-testid="'sc-permission-' + row.id"
          @click="active = row.id"
        >
          <CareIcon :name="row.icon" />
          <span
            >{{ row.title }}<small>{{ row.features }}</small></span
          >
          <strong :class="status(row.id)">{{ label(row.id) }}</strong>
        </button>
      </div>
      <article :key="active" aria-label="Permission details">
        <header>
          <CareIcon :name="current.icon" />
          <h3>{{ current.title }}</h3>
        </header>
        <dl>
          <dt>What is it for?</dt>
          <dd>{{ info.why }}</dd>
          <dt>What do we look at?</dt>
          <dd>{{ info.what }}</dd>
          <dt>And without it?</dt>
          <dd>{{ info.without }}</dd>
        </dl>
        <div v-if="scope && evidence[scope].length" class="results">
          <small v-for="place in places" :key="place.name" :class="place.status">
            <strong>{{ place.name }} · {{ place.status === 'unknown' ? 'Access unknown' : statusLabels[place.status] }}</strong>
            {{ accessNotes[place.status] }}
          </small>
        </div>
        <details @toggle="directions">
          <summary>{{ denied ? 'See why' : 'How does it work?' }}</summary>
          <p>{{ info.how }}</p>
          <p v-if="mac && active !== 'protected'">{{ macSteps(active, version) }}</p>
          <p v-if="scope">If your Mac asks to quit and reopen, finish your jobs and save your work first.</p>
          <p>If this setting is locked, your organisation manages it. Leave it as it is.</p>
        </details>
        <div v-if="scope && asking" class="ask">
          <p>
            {{
              scope === 'folders'
                ? 'To explain space, Computer Care checks names and sizes in your home folder and looks for apps on connected drives. Your Mac may ask about each folder.'
                : 'To explain hidden space, Computer Care needs to check protected app folders. Your Mac may ask for access.'
            }}
          </p>
          <button
            class="btn primary"
            type="button"
            :disabled="disabled"
            data-testid="sc-permission-continue"
            @click="consent(true)"
          >
            Continue
          </button>
          <button class="btn" type="button" :disabled="disabled" data-testid="sc-permission-skip" @click="consent(false)">
            Not now
          </button>
        </div>
        <template v-else-if="scope">
          <small v-if="opted === false">Checks are off. Other features still work.</small>
          <button
            v-if="!opted"
            type="button"
            class="btn primary"
            data-testid="sc-permission-review"
            :disabled="disabled"
            @click="
              asking = true;
              message = '';
            "
          >
            {{ opted === false ? 'Change my choice' : 'Review access' }}
          </button>
          <div v-else class="actions">
            <button
              type="button"
              class="btn primary"
              data-testid="sc-permission-check"
              :disabled="disabled"
              @click="inspect(scope)"
            >
              Check again
            </button>
            <button type="button" class="btn" data-testid="sc-system-privacy" :disabled="disabled" @click="openSettings">
              Open settings
            </button>
            <button type="button" class="btn quiet" data-testid="sc-permission-off" :disabled="disabled" @click="consent(false)">
              Stop checking
            </button>
          </div>
        </template>
        <button
          v-else-if="
            (mac && active !== 'warnings' && status(active) !== 'unused') || (platform === 'windows' && active === 'protected')
          "
          type="button"
          class="btn primary"
          data-testid="sc-system-privacy"
          :disabled="disabled"
          @click="openSettings"
        >
          {{ mac ? 'Open settings' : 'Open Storage' }}
        </button>
        <button
          v-if="(active === 'folders' || active === 'drives') && !asking"
          type="button"
          class="btn quiet"
          data-testid="sc-permission-picker"
          :disabled="disabled"
          @click="$emit('choose')"
        >
          Choose one folder
        </button>
        <p v-if="message" role="status">{{ message }}</p>
      </article>
    </div>
    <footer>
      <p>
        <strong>Computer Care never asks for</strong> your password, camera, microphone, screen, location, contacts, calendar or
        control of other apps.<span v-if="mac"> No Accessibility or System &amp; App Protection Override.</span> Cleaning always
        needs your confirmation.
      </p>
      <details>
        <summary>QuireHut is open source. Anyone can check what it does.</summary>
        <code>{{ address }}</code> <button type="button" class="btn quiet" @click="copy">Copy address</button>
        <span role="status">{{ copyMessage }}</span>
      </details>
    </footer>
  </section>
</template>
<style scoped>
.permissions,
.split,
.places,
article {
  display: grid;
  min-width: 0;
  gap: 12px;
}
.split {
  grid-template-columns: minmax(0, 1.3fr) minmax(0, 1fr);
  gap: clamp(12px, 2cqw, 26px);
}
.places {
  align-content: start;
  gap: 8px;
}
.place,
header,
.actions {
  display: flex;
  align-items: center;
  gap: 10px;
}
.place {
  width: 100%;
  font: inherit;
  text-align: left;
  color: inherit;
  background: #ffffff13;
  border: 1px solid #ffffff4a;
  cursor: pointer;
  border-radius: 16px;
  padding: clamp(8px, 1cqw, 16px);
}
.place:hover {
  background: #ffffff24;
}
.place[aria-pressed='true'] {
  box-shadow: inset 0 0 0 2px #87ffd3;
  background: #ffffff32;
}
.place img {
  width: clamp(38px, 4.7cqw, 64px);
}
.place span {
  flex: 1;
  min-width: 0;
  font: 500 clamp(15px, 1.58cqw, 22px)/1.2 var(--display);
}
small {
  display: block;
  font-size: clamp(12px, 1.18cqw, 16px);
  font-weight: 400;
  line-height: 1.4;
}
.place strong {
  font-size: clamp(12px, 1.2cqw, 16px);
  max-width: 31%;
  text-align: right;
}
.place strong:before {
  content: '';
  display: inline-block;
  width: 0.6em;
  height: 0.6em;
  background: currentColor;
  border-radius: 50%;
  margin-right: 5px;
}
.allowed,
dt,
footer summary {
  color: #92ffd6;
}
.blocked,
.partial {
  color: #ffda8b;
}
article {
  border-radius: 22px;
  background: color-mix(in srgb, var(--edge) 72%, #15133566);
  align-content: start;
  padding: clamp(14px, 1.65cqw, 24px);
  font-size: clamp(14px, 1.3cqw, 18px);
  line-height: 1.32;
}
h3,
p,
dd,
dl {
  margin: 0;
}
header img {
  width: clamp(48px, 5.3cqw, 76px);
}
h3 {
  font: 500 clamp(19px, 2.1cqw, 28px)/1.1 var(--display);
}
dt {
  margin: 8px 0 2px;
}
dt:first-child {
  margin-top: 0;
}
summary {
  cursor: pointer;
  font-weight: 500;
}
details p,
.ask p {
  margin: 7px 0;
}
.actions {
  flex-wrap: wrap;
}
.ask button {
  margin: 3px 6px 0 0;
}
.results {
  display: grid;
  gap: 8px;
}
.results strong {
  display: block;
}
footer {
  padding: 10px 12px;
  border-top: 1px solid #ffffff50;
  font-size: clamp(12px, 1.2cqw, 16px);
  line-height: 1.45;
}
footer details {
  margin-top: 6px;
}
code {
  user-select: text;
}
@container (max-width:760px) {
  .split {
    grid-template-columns: minmax(0, 1fr);
  }
  .place img {
    width: 35px;
  }
}
@media (forced-colors: active) {
  .place[aria-pressed='true'] {
    outline: 2px solid Highlight;
  }
}
</style>
