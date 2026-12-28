<script setup lang="ts">
import { ref } from 'vue';
import { native, asError } from '@/lib/bridge';
import { explain } from '@/lib/format';
import { configure, enabled } from './dispatch';
const pending = ref(false),
  message = ref(''),
  proxy = ref('none'),
  custom = ref('');
async function change(setting: Parameters<typeof configure>[0]) {
  pending.value = true;
  message.value = '';
  try {
    await configure(setting);
    message.value = 'Updated for this project session.';
  } catch (e) {
    message.value = explain(asError(e)).title;
  } finally {
    pending.value = false;
  }
}
</script>
<template>
  <fieldset v-if="native" class="stack" :disabled="pending">
    <legend>Connections</legend>
    <label
      ><input
        type="checkbox"
        :checked="enabled"
        @change="
          change({ act: enabled ? 'clear' : 'enable' }).finally(() => {
            ($event.target as HTMLInputElement).checked = enabled;
          })
        "
      />
      Allow requests to other servers</label
    >
    <p class="hint">
      The selected address, headers, sign-in details, files and body leave this computer only when you send, run, connect or sign
      in.
    </p>
    <template v-if="enabled">
      <div class="row wrap">
        <label
          >Proxy
          <select class="select" v-model="proxy">
            <option value="none">None</option>
            <option value="system">System</option>
            <option value="own">My proxy</option>
          </select></label
        >
        <input
          v-if="proxy === 'own'"
          class="input"
          v-model="custom"
          aria-label="Proxy address"
          placeholder="https://proxy.example.com"
          autocomplete="off"
        />
        <button type="button" class="btn" @click="change({ act: 'proxy', address: proxy === 'own' ? custom : proxy })">
          Apply proxy
        </button>
      </div>
      <div class="row wrap">
        <button class="btn" type="button" @click="change({ act: 'authority' })">Add certificate authority</button>
        <button class="btn" type="button" @click="change({ act: 'identity' })">Add client certificate</button>
      </div>
      <p class="hint">Choose a PEM file. Certificates are always checked.</p>
    </template>
    <p v-if="message" role="status">{{ message }}</p>
  </fieldset>
</template>
