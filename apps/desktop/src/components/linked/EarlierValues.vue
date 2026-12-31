<script setup lang="ts">
import { onBeforeUnmount, shallowRef, ref, watch } from 'vue';
import type { LinkedSnapshot } from '@/bindings/LinkedSnapshot';
import { plural } from '@/lib/format';
import { clearedHistory, settings } from '@/lib/store';
import { earlierValues } from '@/lib/sendTo/snapshots';
/** The values from before each refresh of one link. Choosing one only shows the difference. */
const props = defineProps<{ link: string; disabled?: boolean; /** Goes up after values were kept. */ kept: number }>();
const emit = defineEmits<{ choose: [snapshot: LinkedSnapshot] }>();
const list = shallowRef<LinkedSnapshot[]>([]),
  problem = ref('');
let serial = 0;
watch(
  [() => props.link, () => props.kept, () => settings.keepRecents, clearedHistory],
  async () => {
    const mine = ++serial;
    problem.value = '';
    try {
      const found = settings.keepRecents ? await earlierValues(props.link) : [];
      if (mine === serial) list.value = found ?? [];
    } catch {
      if (mine !== serial) return;
      list.value = [];
      problem.value = 'The earlier values can’t be read. Clear history in History to start again.';
    }
  },
  { immediate: true },
);
onBeforeUnmount(() => serial++);
const when = (taken: number) => new Date(taken).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' });
</script>
<template>
  <details v-if="list.length || problem" class="earlier">
    <summary>Earlier values{{ list.length ? ` (${list.length})` : '' }}</summary>
    <p v-if="problem" role="alert">{{ problem }}</p>
    <ul v-else>
      <li v-for="item in list" :key="item.id">
        <span>{{ when(item.taken) }} · {{ item.source.name }} · {{ plural(item.rows.length, 'row') }}</span>
        <button type="button" class="btn quiet" :disabled="disabled" @click="emit('choose', item)">Compare and go back</button>
      </li>
    </ul>
  </details>
</template>
<style scoped>
.earlier {
  font-size: 13px;
  min-width: 0;
}
summary {
  cursor: pointer;
}
ul {
  display: grid;
  gap: 4px;
  padding: 0;
  margin: 4px 0;
  list-style: none;
}
li {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 4px 8px;
}
li span {
  overflow-wrap: anywhere;
}
</style>
