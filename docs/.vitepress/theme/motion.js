// One choice for every page: whether the backgrounds move. It is kept for the next visit.
import { ref } from 'vue'

const KEY = 'quirehut-still'
export const still = ref(false)

export function setStill(value) {
  still.value = value
  document.documentElement.classList.toggle('q-still', value)
  try {
    if (value) localStorage.setItem(KEY, '1')
    else localStorage.removeItem(KEY)
  } catch {
    // Without storage the choice holds until the page is closed.
  }
}

export function restoreStill() {
  try {
    if (localStorage.getItem(KEY)) setStill(true)
  } catch {
    // Nothing was kept.
  }
}
