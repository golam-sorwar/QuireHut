<script setup>
import { computed, inject } from 'vue'
import { useData, withBase } from 'vitepress'
import Icon from './Icon.vue'
import { href, sections } from './nav.js'

const { page } = useData()
const name = computed(() => page.value.relativePath.replace(/\.md$/, ''))
const close = inject('close-screen')
</script>

<template>
  <nav class="q-screen" aria-label="Mobile navigation">
    <a class="q-nav-download" :href="withBase('/start.html')" :aria-current="name === 'start' ? 'page' : undefined" @click="close"><Icon name="download" :size="16" />Download QuireHut</a>
    <details v-for="section in sections" :key="section.id" :open="section.pages.includes(name) || undefined">
      <summary>{{ section.text }}<Icon name="chevron" :size="16" /></summary>
      <a v-for="[icon, title, , link] in section.items" :key="link" :href="withBase(href(link))" :aria-current="name === link.slice(1) ? 'page' : undefined" @click="close">
        <Icon :name="icon" :size="18" />{{ title }}
      </a>
    </details>
  </nav>
</template>
