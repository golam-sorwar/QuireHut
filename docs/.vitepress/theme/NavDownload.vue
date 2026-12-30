<script setup>
import { computed } from 'vue'
import { useData, withBase } from 'vitepress'
import Icon from './Icon.vue'

const { page } = useData()
const here = computed(() => page.value.relativePath === 'start.md')
</script>

<template>
  <a class="q-nav-download q-nav-end" :href="withBase('/start.html')" :aria-current="here ? 'page' : undefined"><Icon name="download" :size="16" />Download</a>
</template>
