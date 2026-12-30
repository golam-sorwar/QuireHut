<script setup>
import { platformSupport } from './catalog.js'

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
        <a :href="item.anchor" @click="choose(item.anchor, $event)">Choose {{ item.name }}</a>
      </summary>
      <dl class="q-matrix-list">
        <div>
          <dt>Package choice</dt>
          <dd>{{ item.packages }}</dd>
        </div>
        <div>
          <dt>Extra software</dt>
          <dd>{{ item.extras }}</dd>
        </div>
        <div>
          <dt>Permissions &amp; warnings</dt>
          <dd>{{ item.permissions }}</dd>
        </div>
        <div>
          <dt>Platform differences</dt>
          <dd>{{ item.differences }}</dd>
        </div>
      </dl>
    </details>
  </div>
</template>

<style scoped>
.q-matrix {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 12px;
  margin: 14px 0 20px;
}
.q-matrix-card {
  border: 1px solid var(--qh-border);
  border-radius: var(--qh-radius-lg);
  background: var(--qh-surface);
  padding: 14px;
}
.q-matrix-head {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 6px 10px;
  cursor: pointer;
  list-style: none;
}
.q-matrix-head::-webkit-details-marker {
  display: none;
}
.q-matrix-head strong {
  display: block;
  font-size: 16px;
  color: var(--qh-ink);
}
.q-matrix-head small {
  display: block;
  font-size: 12.5px;
  color: var(--qh-ink-muted);
}
.q-matrix-head a {
  font-size: 12.5px;
  font-weight: 650;
  color: var(--qh-accent);
  text-decoration: underline;
  text-underline-offset: 2px;
}
.q-matrix-list {
  display: grid;
  gap: 8px;
  margin: 12px 0 0;
  padding-top: 10px;
  border-top: 1px solid var(--qh-border);
}
.q-matrix-list dt {
  font-size: 11px;
  font-weight: 700;
  text-transform: uppercase;
  letter-spacing: 0.03em;
  color: var(--qh-ink-subtle);
}
.q-matrix-list dd {
  margin: 2px 0 0;
  font-size: 13px;
  line-height: 1.45;
  color: var(--qh-ink);
}

@media (min-width: 960px) {
  .q-matrix-card {
    display: flex;
    flex-direction: column;
  }
  .q-matrix-card:not([open]) .q-matrix-list {
    display: grid;
  }
}
@media (max-width: 959px) {
  .q-matrix {
    grid-template-columns: minmax(0, 1fr);
  }
}
</style>
