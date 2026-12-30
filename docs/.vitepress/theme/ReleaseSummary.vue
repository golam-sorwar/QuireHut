<script setup>
import { withBase } from 'vitepress'
import Icon from './Icon.vue'
import { CURRENT_RELEASE, RELEASE_DATE, RELEASE_NOTES, PUBLISHED_AT } from './catalog.js'
</script>

<template>
  <aside class="q-release" aria-label="Current download">
    <p><strong>{{ CURRENT_RELEASE }}</strong> is the current download, published <time :datetime="PUBLISHED_AT">{{ RELEASE_DATE }}</time>.</p>
    <p class="q-release-links">
      <a class="qh-btn qh-btn-primary" :href="withBase('/start.html')"><Icon name="download" :size="16" />Download</a>
      <a class="qh-btn qh-btn-secondary" :href="RELEASE_NOTES">Release notes</a>
    </p>
  </aside>
</template>

<style scoped>
.q-release {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 12px 20px;
  margin: 18px 0 8px;
  padding: 16px 18px;
  border: 1px solid var(--qh-border);
  border-radius: var(--qh-radius-lg);
  background: var(--qh-surface);
}
.q-release p {
  margin: 0;
  line-height: 1.5;
}
.q-release-links a {
  font-weight: 650;
}
.q-release-links {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
}
</style>
