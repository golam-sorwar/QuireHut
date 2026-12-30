<script setup lang="ts">
import { duration } from '@/lib/capture';
import { bytes } from '@/lib/format';
import type { CaptureTakes } from '../takes';

const open = defineModel<boolean>('open', { required: true });
defineProps<{ takes: CaptureTakes }>();
</script>

<template>
  <section v-if="open" class="tray" aria-label="Recent captures" data-testid="recent-tray">
    <div class="tray-head">
      <strong>Recent captures &amp; recovery</strong>
      <div class="row">
        <button
          v-if="takes.sessionTakes.some((t) => t.status !== 'saved')"
          type="button"
          class="btn"
          data-testid="save-all"
          @click="takes.saveAllUnsaved"
        >
          Save all unsaved
        </button>
        <button type="button" class="btn quiet" @click="open = false">Close</button>
      </div>
    </div>
    <p class="muted small">
      Unsaved captures stay in QuireHut’s local cache until you save or discard them. Saved copies remain where you placed them.
      <template v-if="takes.storageStatus?.freeBytes">
        · {{ bytes(takes.storageStatus.freeBytes) }} free on temporary drive
      </template>
    </p>
    <p v-if="!takes.sessionTakes.length && !takes.diskTakes.length" class="muted">No recent captures yet.</p>
    <ul v-else class="tray-list">
      <li v-for="item in takes.sessionTakes" :key="item.take" class="tray-item" :data-testid="`take-${item.take}`">
        <div class="tray-meta">
          <strong>{{ item.label }}</strong>
          <span class="pill" :class="item.status">{{ item.status }}</span>
          <span v-if="item.width && item.height" class="muted num">{{ item.width }} × {{ item.height }}</span>
          <span v-else-if="item.durationMs" class="muted num">{{ duration(item.durationMs) }}</span>
          <span v-if="item.bytes" class="muted num">{{ bytes(item.bytes) }}</span>
        </div>
        <div class="row">
          <button type="button" class="btn" @click="takes.openTake(item)">Open</button>
          <button type="button" class="btn" @click="takes.copyTake(item.take, item.kind === 'recording')">
            {{ item.kind === 'screenshot' ? 'Copy' : 'Copy file' }}
          </button>
          <button
            type="button"
            class="btn primary"
            :disabled="takes.savingTakes.has(item.take)"
            @click="takes.saveTake(item.take)"
          >
            Save…
          </button>
          <button type="button" class="btn quiet" @click="takes.askDiscard(item.take)">Discard</button>
        </div>
      </li>
      <li
        v-for="disk in takes.diskTakes.filter((d) => !takes.sessionTakes.some((s) => s.take === d.take))"
        :key="disk.take"
        class="tray-item"
      >
        <div class="tray-meta">
          <strong>{{ disk.label || (disk.kind === 'screenshot' ? 'Screenshot' : 'Recording') }}</strong>
          <span class="pill" :class="disk.status">{{ disk.status }}</span>
          <span v-if="disk.bytes" class="muted num">{{ bytes(disk.bytes) }}</span>
        </div>
        <div class="row">
          <button type="button" class="btn primary" @click="takes.openRecoveredTake(disk)">Recover</button>
          <button type="button" class="btn quiet" @click="takes.askDiscard(disk.take)">Discard</button>
        </div>
      </li>
    </ul>
  </section>
</template>

<style scoped>
.tray {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 12px;
  background: var(--panel);
  border: 1px solid var(--line);
  border-radius: var(--r);
  flex: none;
}
.tray-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}
.tray-list {
  list-style: none;
  margin: 0;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: 6px;
  max-height: 220px;
  overflow: auto;
}
.tray-item {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 8px;
  border: 1px solid var(--line);
  border-radius: var(--r-s);
  background: var(--raised);
}
.tray-meta {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
}
.pill {
  display: inline-block;
  padding: 2px 7px;
  border-radius: 999px;
  font-size: 11px;
  font-weight: 600;
  text-transform: capitalize;
  background: var(--sunken);
  color: var(--ink);
}
.pill.saved {
  background: var(--tint);
  color: var(--tint-ink);
}
.pill.unsaved,
.pill.recoverable {
  background: var(--warn-tint);
  color: var(--warn);
}
.pill.incomplete {
  background: var(--danger-tint);
  color: var(--danger);
}
.small {
  font-size: 12px;
}
</style>
