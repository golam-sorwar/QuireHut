<script setup lang="ts">
import { onMounted, ref } from 'vue';
import type { CareLoginItem } from '@/bindings/CareLoginItem';
import { call } from '@/lib/bridge';
const emit = defineEmits<{ close: [] }>();
const items = ref<CareLoginItem[]>();
const asking = ref('');
const busy = ref(false);
const note = ref('');
onMounted(async () => {
  try {
    items.value = await call('careLoginItems');
  } catch {
    note.value = 'Your login items could not be read.';
  }
});
async function change(item: CareLoginItem, confirmed = false) {
  if (busy.value) return;
  if (item.enabled && item.caution && !confirmed) {
    asking.value = item.token;
    return;
  }
  asking.value = '';
  busy.value = true;
  try {
    item.enabled = await call('careSetLoginItem', { token: item.token, enabled: !item.enabled, confirmed });
    note.value = item.enabled
      ? `${item.name} starts again the next time you sign in.`
      : `${item.name} no longer starts when you sign in. It stays open until then. Choose Turn on to undo this.`;
  } catch {
    note.value = `${item.name} was not changed. Close this list and open it again, or use your system’s settings.`;
  } finally {
    busy.value = false;
  }
}
</script>
<template>
  <section class="care-card" aria-label="Your login items" data-testid="sc-login-items">
    <div class="care-actions">
      <h4 class="grow">Your login items</h4>
      <button type="button" class="btn quiet" @click="emit('close')">Close</button>
    </div>
    <p class="hint">Only items of your account are listed. Items that the system manages are in its own settings.</p>
    <p v-if="items?.some((item) => item.source !== 'Launch agent')" class="hint">
      Turn an item on again before you close this list to put it back exactly. Later, its entry can differ a little from before.
    </p>
    <p v-if="note" role="status">{{ note }}</p>
    <p v-if="items && !items.length">No login items of your own were found.</p>
    <ul v-if="items?.length">
      <li v-for="item in items" :key="item.token">
        <div class="care-actions">
          <span class="grow"
            ><bdi>{{ item.name }}</bdi
            ><small>{{ item.source }} · {{ item.enabled ? 'On' : 'Off' }}</small></span
          >
          <button
            type="button"
            class="btn"
            :disabled="busy"
            :aria-label="(item.enabled ? 'Turn off ' : 'Turn on ') + item.name"
            @click="change(item)"
          >
            {{ item.enabled ? 'Turn off' : 'Turn on' }}
          </button>
        </div>
        <div v-if="asking === item.token" class="care-note" role="alert">
          <p>{{ item.caution }}</p>
          <div class="care-actions">
            <button type="button" class="btn danger" :disabled="busy" data-testid="sc-login-confirm" @click="change(item, true)">
              Turn off anyway
            </button>
            <button type="button" class="btn" @click="asking = ''">Keep it on</button>
          </div>
        </div>
      </li>
    </ul>
  </section>
</template>
<style scoped>
ul {
  display: grid;
  gap: 10px;
  margin: 0;
  padding: 0;
  list-style: none;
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
