const byId = id => document.getElementById(id);
const mac = /Mac|iPhone|iPad/.test(navigator.platform);
// Match the native menu. macOS keeps Command-Tab for switching apps.
const shortcutModifier = key => mac && key !== 'Tab' ? 'metaKey' : 'ctrlKey';
const modKey = mac ? '⌘' : 'Ctrl+';
const shiftMod = mac ? '⌘⇧' : 'Ctrl+Shift+';
const historyKey = mac ? 'Y' : 'H';
for (const [selector, hint, key] of [
  ['[data-action="new"]', 'New tab (' + modKey + 'T)', 'Control+T'],
  ['[data-action="new-private"]', 'New private tab (' + shiftMod + 'P)', 'Control+Shift+P'],
  ['#reopen', 'Reopen closed tab (' + shiftMod + 'T)', 'Control+Shift+T'],
  ['#findButton', 'Find in page (' + modKey + 'F)', 'Control+F'],
  ['#zoomOut', 'Zoom out (' + modKey + '-)', 'Control+-'],
  ['#scale', 'Reset zoom (' + modKey + '0)', 'Control+0'],
  ['#zoomIn', 'Zoom in (' + modKey + '+)', 'Control+='],
  ['#reload', 'Reload (' + modKey + 'R)', 'Control+R'],
  ['#address', 'Address or search words (' + modKey + 'L)', 'Control+L'],
  ['#bookmark', 'Bookmark page (' + modKey + 'D)', 'Control+D'],
  ['#libraryButton', 'Bookmarks and history (' + modKey + historyKey + ')', 'Control+' + historyKey],
  ['#splitButton', 'Split view (' + shiftMod + 'S)', 'Control+Shift+S'],
  ['#resources', 'Find tabs and manage resources (' + shiftMod + 'A)', 'Control+Shift+A'],
]) {
  const node = document.querySelector(selector);
  if (node) {
    node.title = hint;
    node.setAttribute('aria-keyshortcuts', mac ? key.replace('Control+', 'Meta+') : key);
  }
}
const send = action => window.ipc.postMessage(action);
const samples = ['Admin','Student','Guide'];
const fixtures = next => next.examples === true ? samples : [];
let state;
let popup, popupAnchor;
function closePopup(restore = false) {
  if (!popup) return;
  const anchor = popupAnchor;
  popup.classList.remove('open');
  if (popup === byId('allTabs')) {
    byId('quickFilter').value = '';
    for (const button of popup.querySelectorAll('button')) button.remove();
  }
  if (popup === matches) {
    complete.hidden = true;
    complete.querySelector('span').textContent = '';
    matches.replaceChildren(complete);
    anchor.removeAttribute('aria-activedescendant');
  }
  if (anchor.hasAttribute('aria-expanded')) anchor.setAttribute('aria-expanded','false');
  popup = popupAnchor = null;
  if (restore && anchor.isConnected) anchor.focus({preventScroll:true});
  reportChrome();
}
function positionPopup() {
  const rect = popupAnchor.getBoundingClientRect();
  const box = popup === matches ? popupAnchor.closest('.bar').getBoundingClientRect() : rect;
  if (popup === matches) popup.style.width = box.width + 'px';
  const page = document.querySelector('main').hidden;
  const limit = page ? 392 : window.innerHeight - 6;
  const top = Math.max(4,Math.min(box.bottom + 4, limit - 120));
  popup.style.top = top + 'px';
  popup.style.maxHeight = Math.min(limit - top, popup === matches ? 236 : 510) + 'px';
  popup.style.left = Math.max(5, Math.min(box.left, window.innerWidth - popup.offsetWidth - 6)) + 'px';
}
function openPopup(node, anchor) {
  if (popup && popup !== node) closePopup();
  popup = node;
  popupAnchor = anchor;
  node.hidden = false;
  node.classList.add('popup','open');
  if (anchor.hasAttribute('aria-expanded')) anchor.setAttribute('aria-expanded','true');
  positionPopup();
  if (node !== matches) {
    node.scrollTop = 0;
    const first = node === allTabs ? quickFilter : node.querySelector('button:not([hidden]):not(:disabled)');
    first?.focus({preventScroll:true});
  }
  reportChrome();
}
for (const kind of ['pointerdown','focusin']) document.addEventListener(kind, event => {
  if (popup && !popupAnchor.contains(event.target) && !popup.contains(event.target)) closePopup();
});
document.addEventListener('keydown', event => {
  if (!popup || popup === matches || event.isComposing || event.keyCode === 229 || event.defaultPrevented) return;
  if (event.key === 'Escape') {
    event.preventDefault();
    closePopup(true);
  } else if (['ArrowUp','ArrowDown','Home','End'].includes(event.key)) {
    if (event.target === quickFilter && quickFilter.value && (event.key === 'Home' || event.key === 'End')) return;
    event.preventDefault();
    const items = Array.from(popup.querySelectorAll('button:not(:disabled)')).filter(node => !node.closest('[hidden]'));
    const index = items.indexOf(document.activeElement);
    const target = event.key === 'Home' ? 0 : event.key === 'End' ? items.length - 1 :
      event.key === 'ArrowUp' ? Math.max(0, index) - 1 : index + 1;
    items[(target + items.length) % items.length]?.focus();
  }
});
function showOverlay(dialog) {
  closePopup();
  dialog.showModal();
  // A pending page can finish loading while the dialog is open.
  send('overlay-open');
  dialog.addEventListener('close', () => send('overlay-close'), {once:true});
}
function element(tag, text, className) {
  const node = document.createElement(tag);
  if (text) node.textContent = text;
  if (className) node.className = className;
  return node;
}
function control(action, title, symbol, label, className) {
  const button = element('button', null, className);
  if (action) button.dataset.action = action;
  button.title = title;
  button.setAttribute('aria-label', title);
  if (symbol) {
    const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
    const use = document.createElementNS(svg.namespaceURI, 'use');
    use.setAttribute('href', '#' + symbol);
    svg.setAttribute('aria-hidden', 'true');
    svg.append(use);
    button.append(svg);
  }
  if (label) button.append(element('span', label));
  return button;
}
document.addEventListener('click', event => {
  const button = event.target.closest('button[data-action]');
  if (button && !button.disabled && !button.closest('[hidden]')) send(button.dataset.action);
  if (popup?.contains(event.target) && event.target.closest('button') && !event.target.closest('#zoom')) closePopup(popup.contains(document.activeElement));
  // Block a second send even before the native pending snapshot arrives.
  if (button === sendStudio && !button.disabled && button.dataset.action) {
    state.studioState = 'pending';
    renderArticle(state.readers.find(reader => reader.current));
    renderNotices(false, false);
    reportChrome();
  }
});
