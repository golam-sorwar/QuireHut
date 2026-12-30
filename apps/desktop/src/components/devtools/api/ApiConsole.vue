<script setup lang="ts">
import { computed, nextTick, onMounted, useTemplateRef, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import { MASKED_SECRET } from '@/lib/devtools';
import { bytes } from '@/lib/format';
import { statusWords } from './response';
import { outcomes } from './outcome';
import { useSession } from './session';
import { coverSecrets } from './spelling';
/** The last requests of this session, newest last. */
const emit = defineEmits<{ close: [] }>();
const { log, known } = useSession();
const clock = new Intl.DateTimeFormat(undefined, { timeStyle: 'medium' });
// A value can be marked as secret after it was sent. It is covered here from then on.
const lines = computed(() =>
  log.lines.value.map((line) => ({
    ...line,
    address: coverSecrets(line.address, known.value, MASKED_SECRET),
    problem: coverSecrets(line.problem, known.value, MASKED_SECRET),
    waiting: line.status === undefined && !line.problem,
    wrong: !!line.problem || (line.status ?? 0) >= 400,
  })),
);
const box = useTemplateRef<HTMLElement>('box');
function end() {
  if (box.value) box.value.scrollTop = box.value.scrollHeight;
}
watch(lines, () => {
  const el = box.value;
  // Whoever reads an older line stays there.
  if (el && el.scrollHeight - el.scrollTop - el.clientHeight < 48) void nextTick(end);
});
onMounted(end);
defineExpose({ focus: () => box.value?.focus({ preventScroll: true }) });
</script>
<template>
  <section class="console" aria-label="Console" @keydown.esc.stop="emit('close')">
    <div class="line top">
      <strong>Console</strong>
      <span class="hint grow clip" title="Kept in memory until the project is closed">{{
        lines.length === 1 ? '1 request' : lines.length + ' requests'
      }}</span>
      <button
        type="button"
        class="btn quiet"
        title="Clear console"
        aria-label="Clear console"
        :disabled="!lines.length"
        @click="log.clear()"
      >
        <AppIcon name="trash" :size="16" />
      </button>
      <button type="button" class="btn quiet" title="Close console" aria-label="Close console" @click="emit('close')">
        <AppIcon name="close" :size="16" />
      </button>
    </div>
    <div ref="box" class="lines scroll selectable" tabindex="0" role="region" aria-label="Sent requests">
      <p v-if="!lines.length" class="hint" role="status">No requests yet. Send one to see it here.</p>
      <table v-else>
        <thead class="sr">
          <tr>
            <th scope="col">Sent at</th>
            <th scope="col">Method</th>
            <th scope="col">Address</th>
            <th scope="col">Status</th>
            <th scope="col">Time</th>
            <th scope="col">Size</th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="item in lines" :key="item.id" :class="{ wrong: item.wrong }">
            <td class="at">{{ clock.format(item.at) }}</td>
            <td>
              <b :data-method="item.method">{{ item.method }}</b>
            </td>
            <td class="address">
              {{ item.address }}<span v-if="item.problem" class="problem-text">{{ item.problem }}</span>
            </td>
            <td class="status">
              {{
                item.waiting
                  ? 'Waiting…'
                  : item.status
                    ? item.status + ' ' + (statusWords[item.status] ?? '')
                    : outcomes[item.outcome ?? 'noAnswer']
              }}
            </td>
            <td class="number">{{ item.elapsed === undefined ? '' : item.elapsed + ' ms' }}</td>
            <td class="number size">{{ item.bytes === undefined ? '' : bytes(item.bytes) }}</td>
          </tr>
        </tbody>
      </table>
    </div>
  </section>
</template>
<style scoped>
.console {
  display: flex;
  flex: none;
  flex-direction: column;
  height: clamp(96px, 30%, 240px);
  background: var(--panel);
  border-top: 1px solid var(--line);
  font-size: 13px;
}
.top {
  flex: none;
  flex-wrap: nowrap;
  min-height: 36px;
  padding: 0 8px 0 16px;
}
.top .btn {
  min-height: 28px;
  padding: 0 8px;
}
.lines {
  flex: 1;
  min-height: 0;
  padding: 0 16px 8px;
}
.lines:focus-visible {
  outline-offset: -2px;
}
.lines p {
  margin: 4px 0;
}
table {
  width: 100%;
  border-collapse: collapse;
  font-variant-numeric: tabular-nums;
}
td {
  padding: 4px 16px 4px 0;
  vertical-align: baseline;
  white-space: nowrap;
  border-top: 1px solid var(--line);
}
tr:first-child td {
  border-top: 0;
}
.at,
.number {
  color: var(--muted);
}
.number {
  padding-right: 0;
  padding-left: 16px;
  text-align: right;
}
.address {
  width: 100%;
  font-family: var(--mono);
  white-space: normal;
  overflow-wrap: anywhere;
}
.problem-text {
  display: block;
  color: var(--danger);
  font-family: var(--font);
}
.wrong .status {
  color: var(--danger);
  font-weight: 600;
}
b {
  font-size: 12px;
}
@container api (max-width: 640px) {
  .at,
  .size,
  .top .hint {
    display: none;
  }
  .top strong {
    flex: 1;
  }
  td {
    padding-right: 8px;
  }
}
</style>
