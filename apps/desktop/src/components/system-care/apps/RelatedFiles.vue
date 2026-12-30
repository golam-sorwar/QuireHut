<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, shallowRef } from 'vue';
import type { CareRelatedReview } from '@/bindings/CareRelatedReview';
import { plural } from '@/lib/format';
import { measured } from '@/lib/system-care/apps/sizes';
import { call } from '@/lib/bridge';
/** The files of one reviewed app: after its removal, or to reset it while it stays. */
const props = defineProps<{ plan: string; reset?: boolean }>();
const emit = defineEmits<{ close: [] }>();
const found = shallowRef<CareRelatedReview>();
const picks = ref(new Set<string>());
const busy = ref(false);
const note = ref('');
let open = true;
const size = computed(() => {
  const chosen = (found.value?.groups ?? []).filter((g) => picks.value.has(g.id));
  return measured(
    chosen.reduce((sum, group) => sum + group.bytes, 0),
    chosen.some((group) => group.partial),
  );
});
async function load() {
  busy.value = true;
  try {
    const next = await call('careAppRelated', { plan: props.plan, reset: !!props.reset });
    if (!open) return;
    found.value = next;
    picks.value = new Set(next.groups.filter((g) => g.selected).map((g) => g.id));
  } catch {
    if (open)
      note.value =
        'Its files could not be checked. Allow protected app data under Privacy, then review the app again. Nothing was moved.';
  } finally {
    busy.value = false;
  }
}
function toggle(id: string) {
  const next = new Set(picks.value);
  if (!next.delete(id)) next.add(id);
  picks.value = next;
}
async function move() {
  const review = found.value;
  if (!review || !picks.value.size || busy.value) return;
  busy.value = true;
  note.value = '';
  // A review can be used once, also when it fails.
  found.value = undefined;
  try {
    const results = await call('careAppTrashRelated', { plan: review.plan, items: [...picks.value] });
    const moved = results.filter((r) => r.status === 'trashed').length;
    const left = results.length - moved;
    note.value =
      (moved ? `${plural(moved, 'item')} moved to Trash. The space returns when you empty Trash.` : 'Nothing was moved.') +
      (left ? ` ${plural(left, 'item')} changed or could not be moved and stayed in place.` : '');
  } catch {
    note.value = 'Nothing was moved. Close the app and its helpers, and check for another copy of it. Then review it again.';
  } finally {
    busy.value = false;
  }
}
onMounted(load);
onBeforeUnmount(() => (open = false));
</script>
<template>
  <section class="care-card related" :aria-label="reset ? 'Reset this app' : 'Other files of this app'" data-testid="sc-related">
    <div class="care-actions">
      <h4 class="grow">{{ reset ? 'Reset this app' : 'Other files of this app' }}</h4>
      <button type="button" class="btn quiet" :disabled="busy" @click="emit('close')">Close</button>
    </div>
    <p v-if="busy && !found" role="status">Checking its files…</p>
    <p v-if="note" role="status" data-testid="sc-related-note">{{ note }}</p>
    <p v-if="found?.copy" data-testid="sc-related-copy">
      {{
        reset
          ? 'This computer has more than one copy of this app, and they share these files. Remove the copies you don’t need first.'
          : 'Another copy of this app is still on this computer or a connected drive. It uses these files, so they stay.'
      }}
    </p>
    <template v-else-if="found">
      <p v-if="reset" class="hint">
        The app starts as if it were new. You may lose its settings and have to sign in again. Restore the files from Trash to
        undo this.
      </p>
      <p v-else class="hint">
        Files that the app makes again are selected. Data, settings and sign-ins are your choice. Everything goes to Trash.
      </p>
      <ul v-if="found.groups.length">
        <li v-for="group in found.groups" :key="group.id">
          <label>
            <input type="checkbox" :checked="picks.has(group.id)" :disabled="busy" @change="toggle(group.id)" />
            <span class="grow"
              >{{ group.category
              }}<small
                ><bdi>{{ group.name }}</bdi></small
              ></span
            >
            <span class="num">{{ measured(group.bytes, group.partial) }}</span>
          </label>
        </li>
      </ul>
      <p v-else>No files with this app’s identifier were found.</p>
      <p v-if="found.kept.length" class="hint">
        These shared folders stay, because other apps may use them: <bdi>{{ found.kept.join(', ') }}</bdi>
      </p>
      <button
        v-if="found.groups.length"
        type="button"
        class="btn danger"
        :disabled="busy || !picks.size"
        data-testid="sc-related-move"
        @click="move"
      >
        Move {{ plural(picks.size, 'item') }} to Trash<template v-if="picks.size"> · {{ size }}</template>
      </button>
    </template>
  </section>
</template>
<style scoped>
ul {
  display: grid;
  gap: 4px;
  margin: 0;
  padding: 0;
  list-style: none;
}
label {
  display: flex;
  align-items: center;
  gap: 10px;
  min-height: 36px;
}
input {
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
