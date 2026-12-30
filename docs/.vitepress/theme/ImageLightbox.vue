<script setup>
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue'
import { useRoute } from 'vitepress'
import Icon from './Icon.vue'

const route = useRoute()
const dialog = ref()
const stage = ref()
const imgEl = ref()
const closeBtn = ref()
const active = ref(null)

// scale === 0 means "Fit to screen"; > 0 means explicit zoom multiplier relative to fit width,
// and fullSize === true renders the image at 1:1 natural pixel width (or minimum 2.5x viewport).
const scale = ref(1)
const fullSize = ref(false)
const naturalWidth = ref(0)
const naturalHeight = ref(0)
const fitWidth = ref(0)
const dragging = ref(false)

let trigger = null
let dragStart = null
let pinchStart = null
let lastTapTime = 0

const MIN_SCALE = 1
const MAX_SCALE = 4
const ZOOM_STEP = 0.5

const isZoomed = computed(() => fullSize.value || scale.value > 1.01)

const zoomLabel = computed(() => {
  if (fullSize.value) return 'Full size'
  if (scale.value <= 1.01) return 'Fit'
  return `${Math.round(scale.value * 100)}%`
})

const imageStyle = computed(() => {
  if (!active.value) return {}
  if (fullSize.value) {
    const target = Math.max(naturalWidth.value || 1400, (fitWidth.value || 360) * 2.5)
    return { width: `${Math.round(target)}px`, maxWidth: 'none', maxHeight: 'none', height: 'auto' }
  }
  if (scale.value > 1.01) {
    const base = fitWidth.value || Math.min(window.innerWidth - 16, 1200)
    return { width: `${Math.round(base * scale.value)}px`, maxWidth: 'none', maxHeight: 'none', height: 'auto' }
  }
  return {}
})

function measureFitWidth() {
  if (!stage.value) return
  const rect = stage.value.getBoundingClientRect()
  const availableW = Math.max(280, rect.width - 16)
  const availableH = Math.max(200, rect.height - 16)
  if (naturalWidth.value > 0 && naturalHeight.value > 0) {
    const ratio = naturalWidth.value / naturalHeight.value
    fitWidth.value = Math.min(availableW, availableH * ratio, naturalWidth.value)
  } else {
    fitWidth.value = availableW
  }
}

function onImageLoad(event) {
  const el = event.target
  naturalWidth.value = el.naturalWidth || 0
  naturalHeight.value = el.naturalHeight || 0
  measureFitWidth()
}

function lockScroll(locked) {
  if (typeof document === 'undefined') return
  document.documentElement.classList.toggle('qh-lightbox-open', locked)
}

function open(src, alt, opener) {
  trigger = opener || document.activeElement
  scale.value = 1
  fullSize.value = false
  naturalWidth.value = 0
  naturalHeight.value = 0
  active.value = { src, alt: alt || 'Application screenshot' }
  lockScroll(true)
  nextTick(() => {
    if (dialog.value && !dialog.value.open) {
      dialog.value.showModal()
      measureFitWidth()
      if (imgEl.value?.complete && imgEl.value.naturalWidth) {
        naturalWidth.value = imgEl.value.naturalWidth
        naturalHeight.value = imgEl.value.naturalHeight
        measureFitWidth()
      }
      closeBtn.value?.focus()
    }
  })
}

function close() {
  if (dialog.value?.open) dialog.value.close()
}

function onClose() {
  active.value = null
  scale.value = 1
  fullSize.value = false
  dragging.value = false
  lockScroll(false)
  const target = trigger
  trigger = null
  if (target && typeof target.focus === 'function') {
    nextTick(() => target.focus())
  }
}

function setScale(nextScale) {
  fullSize.value = false
  scale.value = Math.max(MIN_SCALE, Math.min(MAX_SCALE, Math.round(nextScale * 100) / 100))
  nextTick(() => {
    if (stage.value && scale.value <= 1.01) {
      stage.value.scrollTo({ left: 0, top: 0 })
    }
  })
}

function zoomIn() {
  measureFitWidth()
  if (fullSize.value) return
  setScale(scale.value + ZOOM_STEP)
}

function zoomOut() {
  measureFitWidth()
  if (fullSize.value) {
    fullSize.value = false
    setScale(2)
    return
  }
  setScale(scale.value - ZOOM_STEP)
}

function resetZoom() {
  fullSize.value = false
  setScale(1)
}

function toggleFullSize() {
  measureFitWidth()
  if (fullSize.value) {
    resetZoom()
  } else {
    fullSize.value = true
    scale.value = 1
  }
}

function toggleDoubleZoom() {
  measureFitWidth()
  if (isZoomed.value) resetZoom()
  else setScale(2)
}

function onImageDoubleClick() {
  toggleDoubleZoom()
}

// Mouse drag-to-pan when zoomed
function onPointerDown(event) {
  if (!isZoomed.value || event.pointerType === 'touch' || event.button !== 0 || !stage.value) return
  dragging.value = true
  dragStart = {
    x: event.clientX,
    y: event.clientY,
    left: stage.value.scrollLeft,
    top: stage.value.scrollTop
  }
  stage.value.setPointerCapture?.(event.pointerId)
}

function onPointerMove(event) {
  if (!dragging.value || !dragStart || !stage.value) return
  stage.value.scrollLeft = dragStart.left - (event.clientX - dragStart.x)
  stage.value.scrollTop = dragStart.top - (event.clientY - dragStart.y)
}

function onPointerUp() {
  dragging.value = false
  dragStart = null
}

// Pinch-to-zoom and double-tap on touch screens
function touchDistance(touches) {
  const dx = touches[0].clientX - touches[1].clientX
  const dy = touches[0].clientY - touches[1].clientY
  return Math.hypot(dx, dy)
}

function onTouchStart(event) {
  if (event.touches.length === 2) {
    measureFitWidth()
    fullSize.value = false
    pinchStart = { dist: touchDistance(event.touches), scale: scale.value }
    return
  }
  if (event.touches.length === 1) {
    const now = Date.now()
    if (now - lastTapTime < 280) {
      event.preventDefault()
      toggleDoubleZoom()
      lastTapTime = 0
    } else {
      lastTapTime = now
    }
  }
}

function onTouchMove(event) {
  if (event.touches.length === 2 && pinchStart && pinchStart.dist > 0) {
    event.preventDefault()
    const ratio = touchDistance(event.touches) / pinchStart.dist
    setScale(pinchStart.scale * ratio)
  }
}

function onTouchEnd(event) {
  if (event.touches.length < 2) pinchStart = null
}

function onDialogKeydown(event) {
  if (!active.value) return
  if (event.key === '+' || event.key === '=') {
    event.preventDefault()
    zoomIn()
  } else if (event.key === '-' || event.key === '_') {
    event.preventDefault()
    zoomOut()
  } else if (event.key === '0') {
    event.preventDefault()
    resetZoom()
  }
}

// Make ordinary documentation screenshots keyboard focusable and announceable.
function enhanceDocImages() {
  if (typeof document === 'undefined') return
  for (const img of document.querySelectorAll('.vp-doc p > img')) {
    if (img.dataset.lightboxReady) continue
    img.dataset.lightboxReady = '1'
    img.setAttribute('tabindex', '0')
    img.setAttribute('role', 'button')
    const label = img.getAttribute('alt') || 'Application screenshot'
    img.setAttribute('aria-label', `Enlarge screenshot: ${label}`)
    img.classList.add('qh-zoomable-img')
  }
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

function handleKeydown(event) {
  if (event.key !== 'Enter' && event.key !== ' ') return
  const docImg = event.target.closest?.('.vp-doc p > img[data-lightbox-ready]')
  if (docImg?.src) {
    event.preventDefault()
    open(docImg.currentSrc || docImg.src, docImg.alt, docImg)
  }
}

function onResize() {
  if (active.value) measureFitWidth()
}

watch(() => route.path, () => {
  nextTick(enhanceDocImages)
})

onMounted(() => {
  enhanceDocImages()
  document.addEventListener('click', handleClick)
  document.addEventListener('keydown', handleKeydown)
  window.addEventListener('resize', onResize)
})

onUnmounted(() => {
  lockScroll(false)
  document.removeEventListener('click', handleClick)
  document.removeEventListener('keydown', handleKeydown)
  window.removeEventListener('resize', onResize)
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
      @keydown="onDialogKeydown"
    >
      <div v-if="active" class="qh-lightbox-card">
        <div class="qh-lightbox-bar">
          <div class="qh-lightbox-controls" role="toolbar" aria-label="Image zoom controls">
            <button
              type="button"
              class="qh-lb-btn"
              aria-label="Zoom out"
              :disabled="!isZoomed"
              @click="zoomOut"
            >−</button>
            <span class="qh-lb-scale" aria-live="polite">{{ zoomLabel }}</span>
            <button
              type="button"
              class="qh-lb-btn"
              aria-label="Zoom in"
              :disabled="fullSize || scale >= MAX_SCALE"
              @click="zoomIn"
            >+</button>
            <button
              type="button"
              class="qh-lb-btn qh-lb-text"
              :aria-pressed="!isZoomed"
              @click="resetZoom"
            >Fit</button>
            <button
              type="button"
              class="qh-lb-btn qh-lb-text"
              :aria-pressed="fullSize"
              @click="toggleFullSize"
            >Full size</button>
          </div>
          <button
            ref="closeBtn"
            type="button"
            class="qh-lb-btn qh-lightbox-close"
            aria-label="Close image preview"
            @click="close"
          >
            <Icon name="close" :size="20" />
          </button>
        </div>

        <div
          ref="stage"
          class="qh-lightbox-body"
          :class="{ zoomed: isZoomed, dragging }"
          @pointerdown="onPointerDown"
          @pointermove="onPointerMove"
          @pointerup="onPointerUp"
          @pointercancel="onPointerUp"
          @touchstart="onTouchStart"
          @touchmove="onTouchMove"
          @touchend="onTouchEnd"
        >
          <img
            ref="imgEl"
            :src="active.src"
            :alt="active.alt"
            :style="imageStyle"
            draggable="false"
            @load="onImageLoad"
            @dblclick="onImageDoubleClick"
          >
        </div>

        <div class="qh-lightbox-caption">
          <p>{{ active.alt }}</p>
          <div class="qh-lightbox-meta">
            <small>Double-tap, pinch or use + / − to zoom. Drag or scroll to pan.</small>
            <a :href="active.src" target="_blank" rel="noopener">Open full image</a>
          </div>
        </div>
      </div>
    </dialog>
  </Teleport>
</template>

<style>
html.qh-lightbox-open {
  overflow: hidden;
}
.vp-doc p > img.qh-zoomable-img {
  cursor: zoom-in;
}
.vp-doc p > img.qh-zoomable-img:focus-visible {
  outline: 3px solid var(--vp-c-brand-2);
  outline-offset: 3px;
}
</style>

<style scoped>
.qh-lightbox {
  position: fixed;
  inset: 0;
  width: 100%;
  max-width: none;
  height: 100%;
  max-height: none;
  margin: 0;
  padding: clamp(8px, 2vw, 24px);
  border: 0;
  background: transparent;
  display: grid;
  place-items: center;
}
.qh-lightbox:not([open]) {
  display: none;
}
.qh-lightbox::backdrop {
  background: #0a111ee0;
  backdrop-filter: blur(6px);
}
.qh-lightbox-card {
  display: flex;
  flex-direction: column;
  width: min(1400px, 100%);
  height: min(94dvh, 980px);
  max-height: 100%;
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
  gap: 8px;
  padding: 8px 10px;
  border-bottom: 1px solid var(--qh-border);
  background: var(--qh-surface);
}
.qh-lightbox-controls {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
  min-width: 0;
}
.qh-lb-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-width: 44px;
  min-height: 44px;
  padding: 0 10px;
  border: 1px solid var(--qh-border);
  border-radius: var(--qh-radius-md);
  background: var(--qh-bg);
  color: var(--qh-ink);
  font-size: 16px;
  font-weight: 700;
  text-decoration: none;
  cursor: pointer;
}
.qh-lb-text {
  font-size: 13px;
  font-weight: 650;
  padding: 0 12px;
}
.qh-lb-btn:hover:not(:disabled) {
  border-color: var(--qh-accent);
  color: var(--qh-accent);
}
.qh-lb-btn[aria-pressed='true'] {
  border-color: var(--qh-accent);
  background: var(--qh-accent-soft);
  color: var(--qh-accent);
}
.qh-lb-btn:disabled {
  opacity: 0.45;
  cursor: not-allowed;
}
.qh-lb-scale {
  min-width: 56px;
  text-align: center;
  font-size: 13px;
  font-weight: 700;
  font-variant-numeric: tabular-nums;
  color: var(--qh-ink-muted);
}
.qh-lightbox-close {
  flex: none;
}
.qh-lightbox-body {
  flex: 1;
  min-height: 0;
  overflow: auto;
  -webkit-overflow-scrolling: touch;
  padding: 8px;
  display: flex;
  align-items: center;
  justify-content: center;
  background: var(--qh-surface-subtle);
  touch-action: pan-x pan-y;
}
.qh-lightbox-body.zoomed {
  align-items: flex-start;
  justify-content: flex-start;
  cursor: grab;
}
.qh-lightbox-body.dragging {
  cursor: grabbing;
  user-select: none;
}
.qh-lightbox-body img {
  display: block;
  flex: none;
  max-width: 100%;
  max-height: 100%;
  width: auto;
  height: auto;
  border-radius: var(--qh-radius-sm);
  user-select: none;
}
.qh-lightbox-caption {
  display: grid;
  gap: 4px;
  padding: 8px 14px;
  border-top: 1px solid var(--qh-border);
  background: var(--qh-surface);
  font-size: 12.5px;
  line-height: 1.4;
  color: var(--qh-ink);
}
.qh-lightbox-caption p {
  margin: 0;
}
.qh-lightbox-meta {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 6px 14px;
}
.qh-lightbox-meta small {
  color: var(--qh-ink-muted);
  font-size: 12px;
}
.qh-lightbox-meta a {
  font-size: 12.5px;
  font-weight: 650;
  color: var(--qh-accent);
  text-decoration: underline;
  text-underline-offset: 2px;
}

@media (max-width: 640px) {
  .qh-lightbox {
    padding: 0;
  }
  .qh-lightbox-card {
    width: 100%;
    height: 100dvh;
    max-height: 100dvh;
    border: 0;
    border-radius: 0;
  }
  .qh-lightbox-bar {
    padding: 6px 8px;
    gap: 4px;
  }
  .qh-lightbox-controls {
    gap: 4px;
  }
  .qh-lb-btn {
    min-width: 44px;
    min-height: 44px;
    padding: 0 8px;
  }
  .qh-lb-text {
    font-size: 12.5px;
    padding: 0 9px;
  }
  .qh-lightbox-body {
    padding: 4px;
  }
}
</style>
