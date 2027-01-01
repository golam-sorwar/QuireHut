const tabStrip = byId('tabs');
let tabNodes = new Map();
function tabLoading(tab, loading) {
  tab.classList.toggle('loading', loading);
  tab.firstElementChild.setAttribute('aria-busy', String(loading));
}
// A quiet tile with the first letter of the site stands in for its icon, which
// would need a request. The host name alone picks the colour.
function siteTile(host) {
  const name = plain(host).toLowerCase().replace(/^www\./, '');
  const letter = Array.from(name)[0]?.toLocaleUpperCase() ?? '';
  if (!/^[\p{L}\p{N}]$/u.test(letter)) return null;
  let hash = 0;
  for (const char of name) hash = (hash * 31 + char.codePointAt(0)) % 360;
  return {letter, hue:String(hash)};
}
function hostOf(address) {
  try {
    return new URL(address).hostname;
  } catch {
    return String(address ?? '').replace(/^[a-z]+:\/\//i, '').split(/[/?#:]/)[0];
  }
}
// The letter is drawn from an attribute, so it never joins the name of the tab.
function showTile(node, tile) {
  node.dataset.letter = tile?.letter ?? '';
  if (tile) node.style.setProperty('--hue', tile.hue);
}
function addTab(order, name, icon, select, close, current, loaded, asleep, label = name, reader = {}, tile = null) {
  let tab = tabNodes.get(select);
  if (!tab) {
    tab = element('div', null, 'tab');
    tab.setAttribute('role', 'presentation');
    const button = control(select, '', icon, label, 'label');
    button.querySelector('svg').after(element('span', null, 'tile'));
    button.querySelector('.tile').setAttribute('aria-hidden', 'true');
    button.setAttribute('role', 'tab');
    button.setAttribute('aria-controls', 'browserPanel');
    button.setAttribute('aria-haspopup', 'menu');
    button.setAttribute('aria-expanded', 'false');
    button.setAttribute('aria-keyshortcuts', 'Shift+F10 Delete');
    button.querySelector('span:not(.tile)').dir = 'auto';
    // Pointer shortcuts. The keyboard reaches both through the tab menu and Delete.
    const sound = control(null, '', 'silent', '', 'sound');
    const dismiss = control(close, '', 'cross', '', 'close');
    sound.tabIndex = dismiss.tabIndex = -1;
    tab.append(button, sound, dismiss);
  }
  order.set(select, tab);
  const button = tab.firstElementChild;
  const title = name + (reader.pinned ? ', pinned' : '') + (asleep ? ', asleep' : loaded ? ', loaded' : '') +
    (reader.split ? ', split pane' : '') + (reader.failed && !current ? ', didn’t open' : '');
  const text = button.querySelector('span:not(.tile)');
  const letter = button.querySelector('.tile');
  tab.classList.toggle('lettered', !!tile);
  if (letter.dataset.letter !== (tile?.letter ?? '') || (tile && letter.style.getPropertyValue('--hue') !== tile.hue)) showTile(letter, tile);
  if (button.title !== title || text.textContent !== label) {
    button.title = title;
    button.setAttribute('aria-label', title);
    button.querySelector('use').setAttribute('href', '#' + icon);
    text.textContent = label;
    for (const badge of button.querySelectorAll('.badge')) badge.remove();
    if (asleep) button.append(element('span', 'Asleep', 'badge'));
    if (reader.split) button.append(element('span', 'Split', 'badge'));
    if (reader.failed && !current) button.append(element('span', 'Didn’t open', 'badge'));
    const dismiss = tab.lastElementChild;
    dismiss.title = 'Close ' + name + ' (Delete)';
    dismiss.setAttribute('aria-label', 'Close ' + name);
  }
  const sound = button.nextElementSibling;
  sound.hidden = !reader.muted && !reader.audible;
  sound.title = sound.hidden ? '' : (reader.muted ? 'Unmute ' : 'Mute ') + label;
  sound.setAttribute('aria-label', sound.title);
  sound.querySelector('use').setAttribute('href', reader.muted ? '#silent' : '#speaker');
  if (sound.hidden) delete sound.dataset.action;
  else sound.dataset.action = select.replace('select-', 'mute-');
  tab.classList.toggle('open', loaded);
  tab.classList.toggle('active', current);
  tab.classList.toggle('asleep', asleep);
  tab.classList.toggle('split', !!reader.split);
  tab.classList.toggle('pinned', !!reader.pinned);
  tab.classList.toggle('private', !!reader.private);
  if (button.getAttribute('aria-selected') !== String(current)) button.setAttribute('aria-selected', String(current));
  const loading = !!(current && state.nav.loading);
  if (button.getAttribute('aria-busy') !== String(loading)) tabLoading(tab, loading);
}
function revealTab(tab) {
  if (!tab || tabStrip.scrollWidth <= tabStrip.clientWidth) return;
  // Scroll only the strip, never the address bar or the page below it.
  const bounds = tabStrip.getBoundingClientRect();
  const item = tab.getBoundingClientRect();
  if (item.left < bounds.left) tabStrip.scrollLeft += item.left - bounds.left;
  else if (item.right > bounds.right) tabStrip.scrollLeft += item.right - bounds.right;
}
// Find and other controls can narrow the strip without resizing the window.
const revealActiveTab = () => revealTab(tabStrip.querySelector('.active'));
if (typeof ResizeObserver === 'function') new ResizeObserver(revealActiveTab).observe(tabStrip);
else window.addEventListener('resize', revealActiveTab);
function row(name, status, controls, action, current) {
  const item = element('div', null, 'row');
  const details = element('div', null, 'details');
  const tools = element('div', null, 'tools');
  const open = control(action,'Switch to ' + name + ' · ' + status,'','', 'switch');
  open.setAttribute('aria-current',String(current));
  open.append(element('strong',name),element('span',status));
  details.append(open);
  tools.append(...controls);
  item.append(details, tools);
  byId('list').append(item);
}
const tabFilter = byId('tabFilter');
function filterTabs() {
  const match = tabFilter.value.trim().toLowerCase();
  const items = byId('list').children;
  let found = false;
  for (const item of items) {
    item.hidden = !!match && !item.querySelector('.switch').textContent.toLowerCase().includes(match);
    if (!item.hidden) found = true;
  }
  byId('noTabs').hidden = found;
}
tabFilter.oninput = filterTabs;
tabFilter.onkeydown = event => {
  if (event.isComposing || !['Enter','ArrowDown'].includes(event.key)) return;
  event.preventDefault();
  const first = byId('list').querySelector('.row:not([hidden]) .switch');
  if (event.key === 'Enter') first?.click();
  else first?.focus();
};
const allTabs = byId('allTabs');
const quickFilter = byId('quickFilter');
const tabStatus = allTabs.querySelector('p');
function filterAllTabs() {
  // The strip shows the site name, not a history of full addresses.
  const term = quickFilter.value.trim().toLowerCase().replace(/^https:\/\/([^/?#]+)\/?$/, '$1');
  const privateTab = !!tabStrip.querySelector('.active.private');
  let found = false;
  for (const button of allTabs.querySelectorAll('button')) {
    const tab = tabNodes.get(button.dataset.action);
    const hidden = !!term && (tab.classList.contains('private') !== privateTab || !button.textContent.toLowerCase().includes(term));
    if (button.hidden !== hidden) button.hidden = hidden;
    if (!hidden) found = true;
  }
  const message = found ? '' : 'No matching tabs.';
  if (tabStatus.textContent !== message) tabStatus.textContent = message;
}
function renderAllTabs() {
  // Use only the strip's privacy-filtered labels. Keep unchanged rows in place
  // so background updates don't interrupt typing or reset the scroll position.
  const focused = document.activeElement?.closest('#allTabs button')?.dataset.action;
  const rows = new Map();
  for (const button of allTabs.querySelectorAll('button')) {
    const action = button.dataset.action;
    if (tabNodes.get(action)?.firstElementChild.title === button.title) rows.set(action, button);
    else button.remove();
  }
  let previous = tabStatus;
  let target;
  for (const [action, tab] of tabNodes) {
    const label = tab.firstElementChild;
    let button = rows.get(action);
    if (!button) {
      const icon = label.querySelector('use').getAttribute('href').slice(1);
      button = control(action, label.title, icon, label.querySelector('span:not(.tile)').textContent);
      button.querySelector('span').dir = 'auto';
      if (tab.classList.contains('lettered')) button.querySelector('svg').replaceWith(label.querySelector('.tile').cloneNode(true));
    }
    const current = label.getAttribute('aria-selected');
    if (button.getAttribute('aria-current') !== current) button.setAttribute('aria-current', current);
    if (previous.nextElementSibling !== button) allTabs.insertBefore(button, previous.nextElementSibling);
    previous = button;
    if (focused === action) target = button;
  }
  filterAllTabs();
  if (focused) (target && !target.hidden ? target : quickFilter).focus({preventScroll:true});
}
byId('resources').onclick = () => {
  if (popup === allTabs) return closePopup(true);
  renderAllTabs();
  openPopup(allTabs,byId('resources'));
};
quickFilter.oninput = () => {
  filterAllTabs();
  allTabs.scrollTop = 0;
  reportChrome();
};
quickFilter.onkeydown = event => {
  if (event.key !== 'Enter' || event.isComposing || event.keyCode === 229) return;
  event.preventDefault();
  if (!event.repeat) allTabs.querySelector('button:not([hidden])')?.click();
};
// The program decides which tabs can sleep. A tab in view, a pinned or a private one never does here.
function canSleep(reader) {
  return !!reader.canSuspend && reader.loaded && !reader.current && !reader.split && !reader.pinned && !reader.private;
}
function renderTabs(next) {
  if (tabMenu.classList.contains('open')) closePopup(true);
  const readers = next.readers ?? [];
  const previous = document.activeElement?.dataset?.action;
  const privateTab = readers.some(reader => reader.current && reader.private);
  const previousGroup = document.activeElement?.closest('#list');
  const focused = document.activeElement?.closest('#tabs .tab');
  const selected = tabStrip.querySelector('.active');
  // Badges change the width of preceding tabs without resizing the strip itself.
  let moved = readers.some(reader => {
    const tab = tabNodes.get('select-tab:' + reader.id);
    return tab && (tab.classList.contains('split') !== !!reader.split ||
      tab.classList.contains('asleep') !== (!reader.loaded && !reader.blank) ||
      tab.classList.contains('pinned') !== !!reader.pinned);
  });
  const order = new Map();
  byId('list').replaceChildren();
  let loaded = next.loaded.length, unloaded = Number(next.unloaded);
  const icons = {Admin:'shield', Student:'cap', Guide:'book'};
  for (const name of fixtures(next)) {
    const guide = name === 'Guide';
    const asleep = guide && next.unloaded;
    if (!asleep && !next.loaded.includes(name)) continue;
    const current = name === next.active;
    addTab(order, name, icons[name], name, 'close-' + name, current, !asleep, asleep);
    if (!next.resources) continue;
    const status = asleep ? 'Asleep · select to wake' : current ? 'Selected' : 'Background · test session';
    const controls = [control('close-' + name, 'Close ' + name, 'cross')];
    row(name, status, controls, name, current);
  }
  readers.forEach((reader, index) => {
    const {id, blank, current, pinned} = reader;
    const asleep = !reader.loaded && !blank;
    if (reader.loaded) loaded++;
    if (asleep) unloaded++;
    const hidden = reader.private && !current;
    const session = reader.loaded && (reader.live || reader.local) && sessionVisible(reader,privateTab);
    const prefix = (reader.muted ? 'Muted · ' : '') + (reader.private ? 'Private · ' : '');
    const nickname = session && reader.label;
    const name = hidden ? 'Private tab ' + id : prefix + (blank ? 'New tab' :
      reader.live ? (nickname || reader.pageTitle || 'Session ' + id) + ' · ' + (reader.origin || reader.title) :
      nickname || reader.title);
    const icon = reader.private ? 'lock' : pinned ? 'pin' : 'globe';
    const tile = hidden || reader.private || blank ? null : siteTile(hostOf(reader.origin || reader.title));
    // The strip shows the title of the page. Before it has one, it shows the site.
    const titled = nickname || reader.pageTitle;
    const label = reader.live && !hidden ? (reader.private ? 'Private · ' : '') + (titled ||
      (reader.origin || reader.title).replace(/^https:\/\//,'')) : name;
    addTab(order, name, icon, 'select-tab:' + id, 'close-tab:' + id, current, reader.loaded, asleep, label, hidden ? {...reader, muted:false, audible:false, failed:false} : reader, tile);
    if (!next.resources) return;
    const status = hidden ? 'Switch to manage' : reader.local ? 'Temporary local project · ' + reader.origin :
      blank ? 'New tab' : asleep ? 'Asleep · select to wake' : (pinned ? 'Pinned · ' : '') + (current ? 'Selected' : 'Background');
    const controls = [];
    const add = (action, text, icon, label, style) => {
      const button = control(action + '-tab:' + id, text + ' · ' + name, icon, label, style);
      controls.push(button);
      return button;
    };
    add('left', 'Move left', 'arrow').disabled = readers[index - 1]?.pinned !== pinned;
    add('right', 'Move right', 'arrow', '', 'reverse').disabled = readers[index + 1]?.pinned !== pinned;
    const pin = add('pin', pinned ? 'Unpin' : 'Pin', 'pin');
    pin.setAttribute('aria-pressed', String(pinned));
    pin.setAttribute('aria-describedby', 'unloadHelp');
    if (canSleep(reader) && !hidden) add('suspend', 'Put to sleep', '', 'Put to sleep').setAttribute('aria-describedby', 'unloadHelp');
    if (session) {
      const manage = control(null, 'Manage session · ' + name, 'pen', 'Session');
      manage.dataset.session = id;
      manage.setAttribute('aria-haspopup','dialog');
      manage.onclick = () => manageSession(id);
      controls.push(manage);
      add('duplicate', reader.live ? 'Duplicate tab' : 'Open another session', 'copy');
      if (reader.live) add('mute', reader.muted ? 'Unmute' : 'Mute', reader.muted ? 'silent' : 'speaker');
    }
    add('close', 'Close', 'cross');
    row(name, status, controls, 'select-tab:' + id, current);
  });
  byId('summary').textContent = loaded + ' loaded · ' + unloaded + ' asleep';
  byId('reason').textContent = !next.examples ? '' : next.eligible ? 'Only Guide will be put to sleep.' :
    next.active === 'Guide' ? 'Switch to another tab before putting the guide to sleep.' : '';
  const showUnload = Boolean(next.examples && next.loaded.includes('Guide'));
  byId('unload').hidden = !showUnload;
  byId('unload').disabled = !next.eligible;
  if (showUnload) {
    byId('unload').setAttribute('aria-keyshortcuts', 'Alt+U');
    byId('unload').title = 'Alt+U';
  } else {
    byId('unload').removeAttribute('aria-keyshortcuts');
    byId('unload').removeAttribute('title');
  }
  syncSession();
  if (next.resources) filterTabs();
  else tabFilter.value = '';
  if (previous && previousGroup) {
    const buttons = Array.from(previousGroup.querySelectorAll('button'));
    const fallbacks = [previous];
    if (previous.startsWith('suspend-tab:')) fallbacks.push(previous.replace('suspend-', 'select-'));
    for (const action of fallbacks) {
      const target = buttons.find(button => button.dataset.action === action);
      if (target) {
        target.focus({preventScroll:true});
        break;
      }
    }
  }
  // Reuse each native tab's controls across redirects, pinning and reordering.
  moved ||= order.size !== tabNodes.size;
  for (const [key, tab] of tabNodes) if (!order.has(key)) tab.remove();
  tabNodes = order;
  let cursor = tabStrip.firstElementChild;
  for (const tab of order.values()) {
    if (tab !== cursor) {
      tabStrip.insertBefore(tab, cursor);
      moved = true;
    } else cursor = cursor.nextElementSibling;
  }
  const active = tabStrip.querySelector('.active');
  const target = (focused?.isConnected && active === selected ? focused : active) || tabStrip.firstElementChild;
  for (const tab of order.values()) {
    const index = tab === target ? '0' : '-1';
    if (tab.firstElementChild.getAttribute('tabindex') !== index) tab.firstElementChild.setAttribute('tabindex', index);
  }
  if (focused && !target?.contains(document.activeElement)) target?.firstElementChild.focus({preventScroll:true});
  if (moved || selected !== active) revealTab(target);
  if (popup === allTabs) {
    renderAllTabs();
    reportChrome();
  }
}
// Keep the tab strip and session controls accurate through a background
// redirect without refreshing the foreground page, review or address field.
window.updateTab = ({id, origin, title = null, audible = false, failed = false}) => {
  const page = state?.readers?.find(reader => reader.id === id);
  if (!page?.live || !origin || (page.private && !page.current)) return;
  if (origin === page.origin && title === (page.pageTitle ?? null) && audible === !!page.audible && failed === !!page.failed) return;
  page.origin = page.title = origin;
  page.pageTitle = title;
  page.audible = audible;
  page.failed = failed;
  renderTabs(state);
  renderSplit();
};
const tabMenu = element('div', null, 'popup');
tabMenu.id = 'tabMenu';
tabMenu.setAttribute('role', 'menu');
tabMenu.setAttribute('aria-label', 'Tab actions');
document.body.append(tabMenu);
function showTabMenu(anchor, event) {
  if (tabMenu.classList.contains('open')) closePopup();
  tabMenu.replaceChildren();
  const readers = state.readers ?? [];
  const index = readers.findIndex(reader => 'select-tab:' + reader.id === anchor.dataset.action);
  const reader = readers[index];
  const current = readers.find(tab => tab.current);
  function item(action, text, icon, hint = text) {
    const button = control(Array.isArray(action) ? null : action, hint, icon, text);
    button.setAttribute('role', 'menuitem');
    button.tabIndex = -1;
    button.onclick = click => {
      click.stopPropagation();
      if (!tabMenu.classList.contains('open') || !tabMenu.contains(button)) return;
      closePopup(true);
      if (Array.isArray(action)) action.forEach(send);
      else send(action);
    };
    tabMenu.append(button);
    return button;
  }
  if (reader) {
    const {id, loaded, live, local, muted, pinned} = reader;
    const visible = sessionVisible(reader, current?.private);
    if (visible && loaded) {
      item('duplicate-tab:' + id, local ? 'Open another session' : 'Duplicate tab', 'copy');
      if (live) item('mute-tab:' + id, muted ? 'Unmute tab' : 'Mute tab', muted ? 'speaker' : 'silent');
      if (canSleep(reader) && !reader.private) item('suspend-tab:' + id, 'Put to sleep', 'minus', 'Put to sleep · It wakes when you select it. Text you typed there is lost');
    } else if (visible && !reader.blank && !loaded && !reader.private) {
      item('wake-tab:' + id, 'Wake tab', 'refresh');
    }
    if (reader.current && !reader.private && !local && !state.nav.loading && !byId('bookmark').hidden && state.library?.available) {
      const text = byId('bookmark').getAttribute('aria-pressed') === 'true' ? 'Remove bookmark' : 'Bookmark tab';
      item('bookmark', text, 'star').append(element('kbd', modKey + 'D'));
    }
    if (current && current.private === reader.private && state.active === 'Web' && !state.resources && !state.libraryOpen) {
      if (state.split && (reader.current || reader.split)) item('split-close', 'Close split view', 'minus');
      else if (!reader.current && loaded) item('split-tab:' + id, 'Split with active tab', 'copy');
      else if (reader.current && readers.some(tab => !tab.current && tab.loaded && tab.private === reader.private)) {
        item('split-toggle', 'Split view', 'copy');
      }
    }
    if (tabMenu.childElementCount) tabMenu.append(element('hr'));
    item('pin-tab:' + id, pinned ? 'Unpin tab' : 'Pin tab', 'pin');
    if (index && readers[index - 1].pinned === pinned) item('left-tab:' + id, 'Move left', 'arrow');
    if (index + 1 < readers.length && readers[index + 1].pinned === pinned) {
      item('right-tab:' + id, 'Move right', 'arrow').classList.add('reverse');
    }
    tabMenu.append(element('hr'));
    if (state.canReopen && !current?.private && !reader.private) {
      item('reopen', 'Reopen closed tab', 'restore').append(element('kbd', shiftMod + 'T'));
    }
    // Never queue a second close behind a project, draft or download prompt. A website with unsaved work stays open.
    if (reader.current && !reader.private && !state.examples) {
      const group = (tabs, text) => {
        const targets = tabs.filter(tab => !tab.current && !tab.pinned);
        if (!targets.length || targets.some(tab => tab.private || tab.local || sessionBusy(tab) || tab.split)) return;
        item(targets.map(tab => 'close-tab:' + tab.id), text, 'cross');
      };
      group(readers, 'Close other tabs');
      group(readers.slice(index + 1), 'Close tabs to the right');
    }
  }
  item(anchor.closest('.tab').querySelector('.close').dataset.action, 'Close tab', 'cross', 'Close tab (Delete)').append(element('kbd', 'Delete'));
  openPopup(tabMenu, anchor, event);
}
tabStrip.addEventListener('contextmenu', event => {
  const anchor = event.target.closest('.tab')?.querySelector('.label');
  if (!anchor) return;
  event.preventDefault();
  showTabMenu(anchor, event);
});
tabStrip.addEventListener('keydown', event => {
  if (event.isComposing || event.altKey || event.ctrlKey || event.metaKey) return;
  const tab = event.target.closest('[role="tab"]');
  if (!tab) return;
  if (event.key === 'ContextMenu' || (event.shiftKey && event.key === 'F10')) {
    event.preventDefault();
    showTabMenu(tab);
    return;
  }
  if (event.key === 'Delete') {
    event.preventDefault();
    if (!event.repeat) tab.closest('.tab').querySelector('.close').click();
    return;
  }
  const tabs = Array.from(tabStrip.querySelectorAll('[role="tab"]'));
  const index = tabs.indexOf(tab);
  if (index < 0 || !tabs.length) return;
  let nextIndex = -1;
  if (event.key === 'ArrowRight') nextIndex = (index + 1) % tabs.length;
  else if (event.key === 'ArrowLeft') nextIndex = (index - 1 + tabs.length) % tabs.length;
  else if (event.key === 'Home') nextIndex = 0;
  else if (event.key === 'End') nextIndex = tabs.length - 1;
  if (nextIndex < 0) return;
  event.preventDefault();
  tabStrip.querySelector('[role="tab"][tabindex="0"]').tabIndex = -1;
  tabs[nextIndex].tabIndex = 0;
  tabs[nextIndex].focus({preventScroll:true});
  revealTab(tabs[nextIndex].closest('.tab'));
});
tabStrip.addEventListener('auxclick', event => {
  if (event.button !== 1) return;
  event.preventDefault();
  event.target.closest('.tab')?.querySelector('.close')?.click();
});
tabStrip.addEventListener('wheel', event => {
  if (event.ctrlKey || event.shiftKey || event.deltaX || !event.deltaY || tabStrip.scrollWidth <= tabStrip.clientWidth) return;
  event.preventDefault();
  const unit = event.deltaMode === 1 ? 16 : event.deltaMode === 2 ? tabStrip.clientWidth : 1;
  tabStrip.scrollLeft += event.deltaY * unit;
}, {passive:false});
// Keep titles and addresses out of system drag payloads, including on hosts that block file drops.
let drag, suppressClick = false;
document.addEventListener('pointerdown', event => {
  suppressClick = false;
  const button = event.target.closest('#tabs .label[data-action^="select-tab:"],button[data-bookmark]');
  if (!button || event.button !== 0 || event.pointerType === 'touch') return;
  button.setPointerCapture(event.pointerId);
  drag = {pointer:event.pointerId, x:event.clientX, y:event.clientY, button, source:button.closest('.tab') ?? button};
});
function dropTarget(source, hit) {
  const target = hit?.closest(source.dataset.bookmark ? 'button[data-bookmark]' : '#tabs .tab');
  if (!target || target === source) return null;
  if (source.dataset.bookmark) return target;
  if (target.classList.contains('pinned') !== source.classList.contains('pinned')) return null;
  return target.firstElementChild.dataset.action.startsWith('select-tab:') ? target : null;
}
document.addEventListener('pointermove', event => {
  if (!drag || event.pointerId !== drag.pointer) return;
  if (!suppressClick && Math.hypot(event.clientX - drag.x, event.clientY - drag.y) < 5) return;
  suppressClick = true;
  const {source} = drag;
  source.classList.add('dragging');
  const target = dropTarget(source, document.elementFromPoint(event.clientX, event.clientY));
  if (target === drag.target) return;
  drag.target?.classList.remove('drop-target');
  drag.target = target;
  target?.classList.add('drop-target');
});
function finishDrag(event) {
  if (!drag || event.pointerId !== drag.pointer) return;
  const {source, button, target:highlighted} = drag;
  drag = null;
  source.classList.remove('dragging');
  highlighted?.classList.remove('drop-target');
  if (event.type !== 'pointerup' || !source.isConnected) return;
  // Capture routes even an outside release back to the original button.
  const hit = document.elementFromPoint(event.clientX, event.clientY);
  if (!suppressClick) {
    suppressClick = !button.contains(hit);
    return;
  }
  const target = dropTarget(source, hit);
  if (!target) return;
  if (source.dataset.bookmark) {
    if (source.dataset.bookmark !== target.dataset.bookmark) send('move-bookmark:' + source.dataset.bookmark + ':' + target.dataset.bookmark);
    return;
  }
  const tabs = Array.from(tabStrip.children);
  const distance = tabs.indexOf(target) - tabs.indexOf(source);
  const action = source.firstElementChild.dataset.action.replace('select-', distance < 0 ? 'left-' : 'right-');
  for (let step = 0; step < Math.abs(distance); step++) send(action);
}
for (const type of ['pointerup','pointercancel','lostpointercapture']) document.addEventListener(type, finishDrag);
document.addEventListener('click', event => {
  if (!suppressClick || !event.detail) return;
  suppressClick = false;
  event.stopPropagation();
  event.preventDefault();
}, true);
