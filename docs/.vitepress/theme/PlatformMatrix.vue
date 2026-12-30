<script setup>
import { platformSupport } from './catalog.js'
import Icon from './Icon.vue'

function choose(anchor, event) {
  event.stopPropagation()
  if (typeof window === 'undefined') return
  if (window.location.hash === anchor) {
    event.preventDefault()
    const el = document.getElementById(anchor.slice(1))
    if (el) {
      const navHeight = (document.querySelector('.VPNavBar')?.getBoundingClientRect().height || 64) +
        (document.querySelector('.VPLocalNav')?.getBoundingClientRect().height || 0)
      window.scrollTo({ top: Math.max(0, el.getBoundingClientRect().top + window.scrollY - navHeight - 16), behavior: 'auto' })
    }
  }
}
</script>

<template>
  <div class="q-matrix" role="region" aria-label="Platform compatibility summary">
    <details v-for="(item, idx) in platformSupport" :key="item.id" class="q-matrix-card" :open="idx === 0 || undefined">
      <summary class="q-matrix-head">
        <div>
          <strong>{{ item.name }}</strong>
          <small>{{ item.os }} · {{ item.cpu }}</small>
        </div>
        <Icon class="q-matrix-arrow" name="chevron" :size="18" />
      </summary>
      <dl class="q-matrix-list">
        <div>
          <dt>Installers</dt>
          <dd>{{ item.packages }}</dd>
        </div>
        <div>
          <dt>What you need</dt>
          <dd>{{ item.extras }}</dd>
        </div>
        <div>
          <dt>At the first start</dt>
          <dd>{{ item.permissions }}</dd>
        </div>
        <div>
          <dt>Good to know</dt>
          <dd>{{ item.differences }}</dd>
        </div>
      </dl>
      <a class="q-matrix-link" :href="item.anchor" @click="choose(item.anchor, $event)">Choose a {{ item.name }} installer</a>
    </details>
  </div>
</template>

<style scoped>
.q-matrix {
  display: grid;
  gap: 10px;
  margin: 14px 0 20px;
}
.q-matrix-card {
  border: 1px solid var(--qh-border);
  border-radius: var(--qh-radius-lg);
  background: var(--qh-surface);
}
.q-matrix-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  min-height: 60px;
  margin: 0 !important;
  padding: 10px 18px;
  cursor: pointer;
  list-style: none;
}
.q-matrix-head::-webkit-details-marker {
  display: none;
}
.q-matrix-head strong {
  display: block;
  font-size: 16px;
  line-height: 1.4;
  color: var(--qh-ink);
}
.q-matrix-head small {
  display: block;
  font-size: 13px;
  line-height: 1.45;
  color: var(--qh-ink-muted);
}
.q-matrix-arrow {
  flex: none;
  color: var(--qh-accent);
  transition: transform 0.2s;
}
[open] > .q-matrix-head .q-matrix-arrow {
  transform: rotate(180deg);
}
.q-matrix-list {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 14px 28px;
  margin: 0 18px;
  padding-top: 14px;
  border-top: 1px solid var(--qh-border);
}
.q-matrix-list dt {
  font-size: 13.5px;
  font-weight: 700;
  color: var(--qh-ink);
}
.q-matrix-list dd {
  margin: 2px 0 0;
  font-size: 14px;
  line-height: 1.5;
  color: var(--qh-ink-muted);
}
.q-matrix-link {
  display: inline-flex;
  align-items: center;
  min-height: 44px;
  margin: 6px 18px 8px;
  font-size: 14px;
  font-weight: 650;
}
@media (max-width: 639px) {
  .q-matrix-list {
    grid-template-columns: minmax(0, 1fr);
  }
}
</style>
