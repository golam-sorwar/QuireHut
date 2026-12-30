<script setup>
import { computed, inject, ref } from 'vue'
import { useData, withBase } from 'vitepress'
import Icon from './Icon.vue'
import { href, sections } from './nav.js'

const { page } = useData()
const name = computed(() => page.value.relativePath.replace(/\.md$/, ''))
const close = inject('close-screen')

const expanded = ref(
  Object.fromEntries(sections.map(s => [s.id, s.pages.includes(name.value)]))
)

function toggle(id) {
  expanded.value[id] = !expanded.value[id]
}
</script>

<template>
  <nav class="q-screen" aria-label="Mobile navigation">
    <a class="q-nav-download" :href="withBase('/start.html')" :aria-current="name === 'start' ? 'page' : undefined" @click="close">
      <Icon name="download" :size="16" />Download QuireHut
    </a>
    <div v-for="section in sections" :key="section.id" class="q-screen-group" :class="{ open: expanded[section.id] }">
      <div class="q-screen-head">
        <a
          class="q-screen-title"
          :href="withBase(href(section.link))"
          :aria-current="name === section.link.slice(1) ? 'page' : undefined"
          @click="close"
        >{{ section.text }}</a>
        <button
          type="button"
          class="q-screen-toggle"
          :aria-expanded="Boolean(expanded[section.id])"
          :aria-controls="'q-screen-panel-' + section.id"
          :aria-label="'Toggle ' + section.text + ' links'"
          @click="toggle(section.id)"
        >
          <Icon name="chevron" :size="18" />
        </button>
      </div>
      <div v-show="expanded[section.id]" :id="'q-screen-panel-' + section.id" class="q-screen-items">
        <a
          v-for="[icon, title, , link] in section.items"
          :key="link"
          :href="withBase(href(link))"
          :aria-current="name === link.slice(1) ? 'page' : undefined"
          @click="close"
        >
          <Icon :name="icon" :size="18" />{{ title }}
        </a>
      </div>
    </div>
    <a class="q-screen-solo" :href="withBase('/whats-new.html')" :aria-current="name === 'whats-new' ? 'page' : undefined" @click="close">
      What’s new
    </a>
  </nav>
</template>
