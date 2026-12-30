<script setup>
import { nextTick, onMounted, onUnmounted, ref } from 'vue'
import Icon from './Icon.vue'

const dialog = ref()
const closeBtn = ref()
const active = ref(null)
let trigger = null

function open(src, alt, opener) {
  trigger = opener || document.activeElement
  active.value = { src, alt: alt || 'Application screenshot' }
  nextTick(() => {
    if (dialog.value && !dialog.value.open) {
      dialog.value.showModal()
      closeBtn.value?.focus()
    }
  })
}

function close() {
  if (dialog.value?.open) dialog.value.close()
}

function onClose() {
  active.value = null
  if (trigger && typeof trigger.focus === 'function') {
    trigger.focus()
  }
  trigger = null
}

function handleClick(event) {
  const shotBtn = event.target.closest?.('button[data-lightbox-src]')
  if (shotBtn) {
    event.preventDefault()
    open(shotBtn.dataset.lightboxSrc, shotBtn.dataset.lightboxAlt, shotBtn)
    return
  }
  const windowLink = event.target.closest?.('a.q-window')
  if (windowLink && !event.metaKey && !event.ctrlKey && !event.shiftKey) {
    const img = windowLink.querySelector('img')
    if (img?.src) {
      event.preventDefault()
      open(img.currentSrc || img.src, img.alt, windowLink)
      return
    }
  }
  const docImg = event.target.closest?.('.vp-doc p > img')
  if (docImg?.src) {
    open(docImg.currentSrc || docImg.src, docImg.alt, docImg)
  }
}

onMounted(() => {
  document.addEventListener('click', handleClick)
})
onUnmounted(() => {
  document.removeEventListener('click', handleClick)
})
</script>

<template>
  <Teleport to="body">
    <dialog
      ref="dialog"
      class="qh-lightbox"
      :aria-label="active?.alt || 'Enlarged screenshot'"
      @close="onClose"
      @click.self="close"
    >
      <div v-if="active" class="qh-lightbox-card">
        <div class="qh-lightbox-bar">
          <p class="qh-lightbox-caption">{{ active.alt }}</p>
          <button ref="closeBtn" type="button" class="qh-lightbox-close" aria-label="Close image preview" @click="close">
            <Icon name="close" :size="20" />
          </button>
        </div>
        <div class="qh-lightbox-body">
          <img :src="active.src" :alt="active.alt">
        </div>
      </div>
    </dialog>
  </Teleport>
</template>

<style scoped>
.qh-lightbox {
  position: fixed;
  inset: 0;
  width: 100%;
  max-width: none;
  height: 100%;
  max-height: none;
  margin: 0;
  padding: clamp(12px, 3vw, 32px);
  border: 0;
  background: transparent;
  display: grid;
  place-items: center;
}
.qh-lightbox:not([open]) {
  display: none;
}
.qh-lightbox::backdrop {
  background: #0a111ed9;
  backdrop-filter: blur(6px);
}
.qh-lightbox-card {
  display: flex;
  flex-direction: column;
  width: min(1240px, 100%);
  max-height: calc(100dvh - 32px);
  overflow: hidden;
  border: 1px solid var(--qh-border);
  border-radius: var(--qh-radius-lg);
  background: var(--qh-bg);
  box-shadow: 0 28px 80px -20px #000c;
}
.qh-lightbox-bar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 10px 12px 10px 18px;
  border-bottom: 1px solid var(--qh-border);
  background: var(--qh-surface);
}
.qh-lightbox-caption {
  margin: 0;
  font-size: 13.5px;
  line-height: 1.45;
  color: var(--qh-ink);
}
.qh-lightbox-close {
  display: grid;
  place-items: center;
  flex: none;
  width: 44px;
  height: 44px;
  border: 1px solid var(--qh-border);
  border-radius: var(--qh-radius-md);
  background: var(--qh-bg);
  color: var(--qh-ink);
  cursor: pointer;
}
.qh-lightbox-close:hover {
  border-color: var(--qh-accent);
  color: var(--qh-accent);
}
.qh-lightbox-body {
  overflow: auto;
  padding: 14px;
  display: grid;
  place-items: center;
  background: var(--qh-surface-subtle);
}
.qh-lightbox-body img {
  display: block;
  max-width: 100%;
  max-height: calc(100dvh - 130px);
  width: auto;
  height: auto;
  border-radius: var(--qh-radius-sm);
}
</style>
