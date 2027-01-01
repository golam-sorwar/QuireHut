const byId = id => document.getElementById(id);
const mac = /Mac|iPhone|iPad/.test(navigator.platform);
// Only there is the page seen through the toolbar. Linux cuts the toolbar to the shape of its menus.
document.documentElement.classList.toggle('mac', mac);
// Match the native menu. macOS keeps Command-Tab for switching apps.
const shortcutModifier = key => mac && key !== 'Tab' ? 'metaKey' : 'ctrlKey';
const modKey = mac ? '⌘' : 'Ctrl+';
const shiftMod = mac ? '⌘⇧' : 'Ctrl+Shift+';
const historyKey = mac ? 'Y' : 'H';
for (const [selector, hint, key] of [
  ['[data-action="new"]', 'New tab (' + modKey + 'T)', 'Control+T'],
  ['[data-action="new-private"]', 'New private tab (' + shiftMod + 'N)', 'Control+Shift+N'],
  ['#reopen', 'Reopen closed tab (' + shiftMod + 'T)', 'Control+Shift+T'],
  ['#findButton', 'Find in page (' + modKey + 'F)', 'Control+F'],
  ['#zoomOut', 'Zoom out (' + modKey + '-)', 'Control+-'],
  ['#scale', 'Reset zoom (' + modKey + '0)', 'Control+0'],
  ['#zoomIn', 'Zoom in (' + modKey + '+)', 'Control+='],
  ['#reload', 'Reload (' + modKey + 'R)', 'Control+R'],
  ['#printButton', 'Print (' + modKey + 'P)', 'Control+P'],
  ['#downloadsItem', 'Downloads (' + modKey + 'J)', 'Control+J'],
  ['#address', 'Address or search words (' + modKey + 'L)', 'Control+L'],
  ['#bookmark', 'Bookmark page (' + modKey + 'D)', 'Control+D'],
  ['#libraryButton', 'Bookmarks and history (' + modKey + historyKey + ')', 'Control+' + historyKey],
  ['#splitButton', 'Split view (' + shiftMod + 'S)', 'Control+Shift+S'],
  ['#resources', 'Find tabs and manage resources (' + shiftMod + 'A)', 'Control+Shift+A'],
  ['#commandButton', 'Command bar (' + shiftMod + 'K)', 'Control+Shift+K'],
  ['#compactButton', 'Compact view (' + shiftMod + 'D)', 'Control+Shift+D'],
]) {
  const node = document.querySelector(selector);
  if (node) {
    node.title = hint;
    node.setAttribute('aria-keyshortcuts', mac ? key.replace('Control+', 'Meta+') : key);
  }
}
const send = action => window.ipc.postMessage(action);
// Site text can carry direction and control marks that disguise what it says.
const plain = text => String(text ?? '').replace(/[\u0000-\u001f\u007f-\u009f\u061c\u200e\u200f\u202a-\u202e\u2066-\u2069]/g, '');
const samples = ['Admin','Student','Guide'];
const fixtures = next => next.examples === true ? samples : [];
let state;
let popup, popupAnchor;
// Over a page, the window draws the toolbar as large as itself and transparent,
// so a menu or dialog can show above the page without moving it.
const overlayDialogs = new Set();
let overlaid = false, overlayQueued = false;
function syncOverlay(now = false) {
  if (!now) {
    // Let a popup that closes and opens again in one step stay one overlay.
    if (!overlayQueued) queueMicrotask(() => {
      overlayQueued = false;
      syncOverlay(true);
    });
    overlayQueued = true;
    return;
  }
  const open = overlayDialogs.size > 0 || (!!popup && document.querySelector('main').hidden);
  if (open === overlaid) return;
  overlaid = open;
  // Only some systems can draw the page under the toolbar. Elsewhere the window hides the page meanwhile.
  document.documentElement.classList.toggle('over', open && state?.overPage === true && !!state.nav?.current && document.querySelector('main').hidden);
  send(open ? 'overlay-open' : 'overlay-close');
  reportPanel();
}
// Linux shows only this part of the toolbar over the page. The place without transforms is where an animation ends.
let reportedPanel = '';
function reportPanel() {
  const dialog = [...overlayDialogs].at(-1);
  const node = overlaid && document.documentElement.classList.contains('over') ? dialog ?? popup : null;
  const text = node ? ['overlay-at', dialog ? 'dialog' : 'menu', node.offsetLeft, node.offsetTop, node.offsetWidth, node.offsetHeight].join(':') : '';
  if (text && text !== reportedPanel) send(text);
  reportedPanel = text;
  // Watching starts with a report, so the same node is never watched twice.
  if (node === watchedPanel) return;
  panelSize?.disconnect();
  if (node) panelSize?.observe(node);
  watchedPanel = node;
}
let watchedPanel = null;
const panelSize = window.ResizeObserver && new ResizeObserver(() => reportPanel());
function closePopup(restore = false) {
  if (!popup) return;
  const anchor = popupAnchor;
  popup.classList.remove('open');
  if (popup === byId('allTabs')) {
    byId('quickFilter').value = '';
    for (const button of popup.querySelectorAll('button')) button.remove();
  }
  if (popup === matches) suggestions.clear();
  if (popup === commandBar) results.clear();
  if (anchor.hasAttribute('aria-expanded')) anchor.setAttribute('aria-expanded','false');
  popup = popupAnchor = null;
  if (restore && anchor.isConnected) anchor.focus({preventScroll:true});
  syncOverlay();
}
function positionPopup() {
  const rect = popupAnchor.getBoundingClientRect();
  const box = popup === matches ? popupAnchor.closest('.bar').getBoundingClientRect() : rect;
  if (popup === matches) popup.style.width = box.width + 'px';
  // Over a page the window grows to its full size only after this popup opens.
  const limit = Math.max(window.innerHeight, document.querySelector('main').hidden ? 398 : 0) - 6;
  const card = popup.classList.contains('card');
  const beside = vertical() && !!popupAnchor.closest('#tabs');
  const menu = popup === extraTools || popup === tabMenu;
  const below = (card || popup === commandBar ? document.querySelector('header').getBoundingClientRect().bottom :
    beside ? rect.top - 8 : box.bottom) + 4;
  // A menu low in the window moves up instead of becoming a slit.
  const room = limit - below >= 240 ? limit - below : popup === matches ? Math.max(120, limit - below) : limit - 4;
  popup.style.maxHeight = Math.min(room, popup === matches ? 236 : card || menu ? limit : 640) + 'px';
  popup.classList.remove('wide');
  // What does not fit below each other stands in two columns. Very large text scrolls instead.
  if (menu && popup.scrollHeight > popup.clientHeight) {
    popup.classList.add('wide');
    if (popup.scrollWidth > popup.clientWidth) popup.classList.remove('wide');
  }
  popup.style.top = Math.max(4, Math.min(below, limit - (popup === matches ? 120 : popup.offsetHeight))) + 'px';
  const width = popup.offsetWidth;
  const end = window.innerWidth - width - 6;
  // Menus of controls at the right end open towards the left.
  const right = popup !== matches && rect.left > window.innerWidth / 2;
  popup.style.left = Math.max(5, Math.min(end, card ? end : popup === commandBar ? (window.innerWidth - width) / 2 :
    beside ? rect.right + 8 : right ? box.right - width : box.left)) + 'px';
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
    const title = node.querySelector('h2');
    if (title) title.tabIndex = -1;
    (node.querySelector('input:not([type=checkbox]),button:not([hidden]):not(:disabled):not(.shut):not(.erases)') ?? title)
?.focus({preventScroll:true});
  }
  syncOverlay();
}
for (const kind of ['pointerdown','focusin']) document.addEventListener(kind, event => {
  if (popup && !popupAnchor.contains(event.target) && !popup.contains(event.target)) closePopup();
});
document.addEventListener('keydown', event => {
  if (!popup || popup === matches || event.isComposing || event.keyCode === 229 || event.defaultPrevented) return;
  if (event.key === 'Escape') {
    event.preventDefault();
    closePopup(true);
  } else if (['ArrowUp','ArrowDown','Home','End'].includes(event.key) ||
      (['ArrowLeft','ArrowRight'].includes(event.key) && event.target.closest('.tints'))) {
    if (event.target === quickFilter && quickFilter.value && (event.key === 'Home' || event.key === 'End')) return;
    event.preventDefault();
    const items = Array.from(popup.querySelectorAll('button:not(:disabled)')).filter(node => !node.closest('[hidden]'));
    const index = items.indexOf(document.activeElement);
    const target = event.key === 'Home' ? 0 : event.key === 'End' ? items.length - 1 :
      ['ArrowUp','ArrowLeft'].includes(event.key) ? Math.max(0, index) - 1 : index + 1;
    items[(target + items.length) % items.length]?.focus();
  }
});
function showOverlay(dialog) {
  closePopup();
  dialog.showModal();
  // A pending page can finish loading while the dialog is open.
  overlayDialogs.add(dialog);
  syncOverlay(true);
  dialog.addEventListener('close', () => {
    overlayDialogs.delete(dialog);
    syncOverlay(true);
  }, {once:true});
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
  // Zoom, Cancel and Dismiss leave their panel open for the next step.
  if (popup?.contains(event.target) && event.target.closest('button') &&
      !event.target.closest('#zoom, [data-action^="cancel-download:"], [data-action^="dismiss-download:"]')) {
    closePopup(popup.contains(document.activeElement));
  }
  // Block a second send even before the native pending snapshot arrives.
  if (button === sendStudio && !button.disabled && button.dataset.action) {
    state.studioState = 'pending';
    renderArticle(state.readers.find(reader => reader.current));
    renderNotices(false, false);
    reportChrome();
  }
});
