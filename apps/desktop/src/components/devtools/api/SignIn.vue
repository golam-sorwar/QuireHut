<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import type { ApiProject } from '@/bindings/ApiProject';
import type { ApiEnvironment } from '@/bindings/ApiEnvironment';
import type { ApiSignIn } from '@/bindings/ApiSignIn';
import { native, asError } from '@/lib/bridge';
import { explain } from '@/lib/format';
import { readyRequest, type Secrets, addressCredential, pastedField } from './request';
import { signIn, displayTarget } from './dispatch';

const props = defineProps<{
  project: ApiProject;
  index: number;
  credentials: Secrets;
  environment: ApiEnvironment;
  environmentId: string;
  address: string;
}>();
const request = computed(() => props.project.requests[props.index]!);
const parts = computed(() => props.project.folders?.[props.index] ?? []);
const scope = ref(0),
  mode = ref(''),
  slot = ref(''),
  secret = ref(''),
  header = ref(''),
  user = ref('');
const clientId = ref(''),
  tokenUrl = ref(''),
  authorizeUrl = ref(''),
  permission = ref('');
const message = ref(''),
  pending = ref(false),
  error = ref('');
const path = computed(() => parts.value.slice(0, scope.value));
const folder = computed(() => props.project.groups?.find((g) => JSON.stringify(g.path) === JSON.stringify(path.value)));
const inherited = computed(() => !request.value.signIn && readyRequest(props.project, props.index).signIn);
const oauth = computed(() => ['client', 'pkce'].includes(mode.value));
const applied = computed(() => (scope.value ? folder.value?.signIn : request.value.signIn));
const options: Record<string, string> = {
  none: 'No sign-in',
  bearer: 'Bearer',
  key: 'API key',
  basic: 'Basic',
  client: 'OAuth 2 · Client credentials',
  pkce: 'OAuth 2 · Browser with PKCE',
};
function load() {
  const config = applied.value;
  mode.value = config?.kind ?? '';
  slot.value = config?.slot ?? '';
  user.value = config?.username ?? '';
  header.value = config?.header ?? 'X-API-Key';
  clientId.value = config?.clientId ?? '';
  tokenUrl.value = config?.tokenUrl ?? '';
  authorizeUrl.value = config?.authorizeUrl ?? '';
  permission.value = config?.scope ?? '';
  secret.value = '';
  error.value = '';
  message.value = '';
}
watch([scope, request, () => props.environment], load, { immediate: true });
function chooseMode() {
  secret.value = '';
  message.value = '';
  error.value = '';
  if (!slot.value) slot.value = 'login';
}
function config(): ApiSignIn | undefined {
  if (!mode.value) return;
  const item: ApiSignIn = { kind: mode.value, slot: mode.value === 'none' ? '' : slot.value.trim() };
  if (mode.value === 'basic') item.username = user.value.trim();
  if (mode.value === 'key') item.header = header.value.trim() || 'X-API-Key';
  if (oauth.value) {
    item.clientId = clientId.value.trim();
    item.tokenUrl = tokenUrl.value.trim();
    item.scope = permission.value.trim();
    if (mode.value === 'pkce') item.authorizeUrl = authorizeUrl.value.trim();
  }
  return item;
}
async function apply(connect = false) {
  const next = config();
  error.value = '';
  message.value = '';
  if (next && next.kind !== 'none') {
    if (!/^[\w.-]{1,128}$/.test(next.slot)) {
      error.value = 'Use letters, numbers, dots, dashes or underscores for the secret name.';
      return;
    }
    if (next.header && !/^[a-zA-Z0-9_-]+$/.test(next.header)) {
      error.value = 'Choose a header name without spaces.';
      return;
    }
    if (
      addressCredential(next.tokenUrl ?? '') ||
      addressCredential(next.authorizeUrl ?? '') ||
      Object.values(next).some((v) => pastedField({ kind: 'plain', name: '', value: String(v) }))
    ) {
      error.value = 'Remove credentials from the sign-in settings. Use a secret field.';
      return;
    }
    const fields = props.environment.variables;
    const old = fields.find((f) => f.name.trim() === next.slot);
    if (old?.kind === 'plain') {
      error.value = 'This variable already has a visible value. Choose a different name.';
      return;
    }
    if (!oauth.value) {
      const f = old ?? { kind: 'secret' as const, name: next.slot };
      if (!old) fields.push(f);
      if (secret.value) props.credentials.set(f, secret.value);
    }
  }
  if (!scope.value) request.value.signIn = next;
  else if (folder.value) folder.value.signIn = next;
  else if (next) {
    props.project.groups ??= [];
    props.project.groups.push({ path: [...path.value], signIn: next });
  }
  message.value = 'Sign-in settings updated. Secret values stay in this session.';
  const value = secret.value;
  secret.value = '';
  if (connect && next && oauth.value && native) {
    pending.value = true;
    message.value = '';
    try {
      await signIn(next, value, props.environmentId, props.address);
      message.value = 'Signed in for this project session.';
    } catch (e) {
      error.value = explain(asError(e)).title;
    } finally {
      pending.value = false;
    }
  }
}
</script>
<template>
  <fieldset class="stack" :disabled="pending">
    <legend>Sign-in settings</legend>
    <label v-if="parts.length"
      >Apply sign-in to
      <select class="select" v-model="scope" aria-label="Apply sign-in to">
        <option :value="0">This request</option>
        <option v-for="(_, index) in parts" :value="index + 1" :key="index">{{ parts.slice(0, index + 1).join(' / ') }}</option>
      </select>
    </label>
    <label
      >Sign-in method<select class="select" aria-label="Sign-in method" v-model="mode" @change="chooseMode">
        <option value="">Use folder setting</option>
        <option v-for="(label, id) of options" :key="id" :value="id">{{ label }}</option>
      </select></label
    >
    <p v-if="!scope && inherited" class="hint">Folder setting · {{ options[inherited.kind] }} {{ inherited.slot }}</p>
    <template v-if="mode && mode !== 'none'">
      <label>Secret variable<input class="input" aria-label="Secret variable" v-model="slot" autocomplete="off" /></label>
      <label v-if="mode === 'key'"
        >Header<input class="input" aria-label="API key header" v-model="header" autocomplete="off"
      /></label>
      <label v-if="mode === 'basic'"
        >Username<input class="input" aria-label="Username" v-model="user" autocomplete="off"
      /></label>
      <template v-if="oauth">
        <label>Client ID<input class="input" aria-label="Client ID" v-model="clientId" autocomplete="off" /></label>
        <label v-if="mode === 'pkce'"
          >Authorization URL<input class="input" aria-label="Authorization URL" v-model="authorizeUrl" autocomplete="off"
        /></label>
        <label>Token URL<input class="input" aria-label="Token URL" v-model="tokenUrl" autocomplete="off" /></label>
        <label>Scope<input class="input" aria-label="Scope" v-model="permission" autocomplete="off" /></label>
        <p v-if="!native" class="hint">Open this project in the desktop app to sign in with OAuth.</p>
      </template>
      <label
        >{{ oauth ? 'Client secret' : mode === 'key' ? 'API key' : mode === 'basic' ? 'Password' : 'Token' }}
        <input
          class="input"
          aria-label="Sign-in secret"
          v-model="secret"
          type="password"
          maxlength="16000"
          autocomplete="new-password"
          placeholder="For this session only"
        />
      </label>
    </template>
    <button class="btn" type="button" @click="apply()">Apply sign-in</button>
    <template v-if="oauth && native">
      <p class="hint">{{ displayTarget(address) }} · Sign in through {{ displayTarget(tokenUrl).replace('Sends to ', '') }}</p>
      <button class="btn" type="button" @click="apply(true)">{{ pending ? 'Signing in…' : 'Sign in' }}</button>
    </template>
    <p v-if="message" class="hint" role="status">{{ message }}</p>
    <p v-if="error" role="alert">{{ error }}</p>
  </fieldset>
</template>
<style scoped>
fieldset {
  min-width: 0;
  margin: 0;
  padding: 0;
  border: 0;
}
legend {
  font-weight: 600;
  margin-bottom: 10px;
}
label {
  display: grid;
  gap: 4px;
  font-size: 12px;
  color: var(--muted);
}
.input,
.select {
  color: var(--ink);
  font-size: 13px;
}
</style>
