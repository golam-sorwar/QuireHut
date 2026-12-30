<script setup>
import { computed } from 'vue'
import { useData } from 'vitepress'
import Icon from './Icon.vue'

const kickers = {
  help: ['book', 'User guides'],
  tools: ['layers', 'Features & guides'],
  'whats-new': ['layers', 'Releases & roadmap'],
  developers: ['code', 'For developers'],
  'developer-tools': ['code', 'Desktop guide'],
  privacy: ['lock', 'Privacy'],
  start: ['download', 'Downloads']
}
const { page } = useData()
const kicker = computed(() => kickers[page.value.relativePath.replace(/\.md$/, '')])
</script>

<template>
  <p v-if="kicker" class="q-kicker"><Icon :name="kicker[0]" :size="16" />{{ kicker[1] }}</p>
</template>
