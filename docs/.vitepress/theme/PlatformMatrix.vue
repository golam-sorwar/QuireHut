<script setup>
import { platformSupport } from './catalog.js'
</script>

<template>
  <div class="q-matrix" role="region" aria-label="Platform compatibility summary">
    <article v-for="item in platformSupport" :key="item.id" class="q-matrix-card">
      <header class="q-matrix-head">
        <h3>{{ item.name }}</h3>
        <a :href="item.anchor">Go to {{ item.name }} download</a>
      </header>
      <dl class="q-matrix-list">
        <div>
          <dt>Operating system</dt>
          <dd>{{ item.os }}</dd>
        </div>
        <div>
          <dt>Processor</dt>
          <dd>{{ item.cpu }}</dd>
        </div>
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
    </article>
  </div>
</template>

<style scoped>
.q-matrix {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 14px;
  margin: 16px 0 24px;
}
.q-matrix-card {
  display: flex;
  flex-direction: column;
  padding: 16px;
  border: 1px solid var(--vp-c-divider);
  border-radius: 16px;
  background: var(--vp-c-bg-soft);
}
.q-matrix-head {
  display: flex;
  flex-wrap: wrap;
  align-items: baseline;
  justify-content: space-between;
  gap: 6px 10px;
  padding-bottom: 10px;
  margin-bottom: 10px;
  border-bottom: 1px solid var(--vp-c-divider);
}
.q-matrix-head h3 {
  margin: 0 !important;
  font-size: 17px !important;
  font-weight: 700;
  color: var(--vp-c-text-1);
}
.q-matrix-head a {
  font-size: 12.5px;
  font-weight: 650;
  color: var(--vp-c-brand-1);
  text-decoration: underline;
  text-underline-offset: 2px;
}
.q-matrix-list {
  display: grid;
  gap: 10px;
  margin: 0;
}
.q-matrix-list dt {
  font-size: 11.5px;
  font-weight: 700;
  text-transform: uppercase;
  letter-spacing: 0.03em;
  color: var(--vp-c-text-2);
}
.q-matrix-list dd {
  margin: 2px 0 0;
  font-size: 13.5px;
  line-height: 1.5;
  color: var(--vp-c-text-1);
}

@media (max-width: 959px) {
  .q-matrix {
    grid-template-columns: minmax(0, 1fr);
  }
}
</style>
