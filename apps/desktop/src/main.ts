import { createApp } from 'vue';
import { typing } from './lib/shortcuts';
import { startUpdates } from './lib/updates';
import App from './App.vue';
import CaptureController from './views/CaptureController.vue';
import CaptureWindow from './views/CaptureWindow.vue';
import CardWindow from './capture/card/CardWindow.vue';
import OverlayWindow from './capture/overlay/OverlayWindow.vue';
import PinWindow from './capture/pins/PinWindow.vue';
import QuickNoteWindow from './views/QuickNoteWindow.vue';
import { report, start } from './lib/store';
import './styles/base.css';

const query = new URLSearchParams(location.search),
  /** The recording bar, quick note and capture windows are windows of their own, without the rest of the application. */
  small = {
    'capture-controller': CaptureController,
    'quick-note': QuickNoteWindow,
    'capture-overlay': OverlayWindow,
    'capture-card': CardWindow,
    'capture-camera': CaptureWindow,
    'capture-pin': PinWindow,
    'capture-draw': CaptureWindow,
    'capture-notes': CaptureWindow,
  }[query.get('window') ?? ''];
if (small && query.get('theme')) document.documentElement.dataset.theme = query.get('theme')!;

const app = createApp(small ?? App);
app.config.errorHandler = (e) => {
  if (import.meta.env.DEV) console.error(e);
  if (!small) report(e);
};
app.mount('#app');
if (!small) {
  void start().then(startUpdates).catch(report);
}

// The web view's own menu offers Reload, which would drop unsaved work. Text boxes keep theirs for spelling and paste.
addEventListener('contextmenu', (e) => {
  if (!typing(e.target)) e.preventDefault();
});
