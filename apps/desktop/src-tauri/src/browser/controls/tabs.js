const tabStrip = byId('tabs');
let tabNodes = new Map();
// Tabs stand side by side at the top, or below each other at the side.
const vertical = () => document.documentElement.classList.contains('side');
const sleepWords = tab => tab.loaded || tab.blank ? '' : tab.slept ? 'Went to sleep by itself' : 'Asleep';
// The strip shows the title of the page. Before it has one, it shows the site.
const tabText = tab => tab.label || plain(tab.pageTitle) || (tab.origin || tab.title).replace(/^https:\/\//, '');
const tabCount = count => count === 1 ? '1 tab' : count + ' tabs';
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
  const title = name + (reader.pinned ? ', pinned' : '') + (asleep ? reader.slept ? ', went to sleep by itself' : ', asleep' : loaded ? ', loaded' : '') +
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
  const group = groupOf(reader);
  tab.hidden = !!group && !group.open && !current && !reader.split;
  if (group) tab.dataset.tint = group.colour;
  else delete tab.dataset.tint;
  if (button.getAttribute('aria-selected') !== String(current)) button.setAttribute('aria-selected', String(current));
  const loading = !!(current && state.nav.loading);
  if (button.getAttribute('aria-busy') !== String(loading)) tabLoading(tab, loading);
}
function revealTab(tab) {
  const [start, end, place, size] = vertical() ? ['top', 'bottom', 'scrollTop', 'Height'] : ['left', 'right', 'scrollLeft', 'Width'];
  if (!tab || tabStrip['scroll' + size] <= tabStrip['client' + size]) return;
  // Scroll only the strip, never the address bar or the page below it.
  const bounds = tabStrip.getBoundingClientRect();
  const item = tab.getBoundingClientRect();
  if (item[start] < bounds[start]) tabStrip[place] += item[start] - bounds[start];
  else if (item[end] > bounds[end]) tabStrip[place] += item[end] - bounds[end];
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
const inSearchProfile = tab => !tab.private && (tab.profile ?? state.profiles?.[0]?.id) === (state.profile ?? undefined);
function tabMatcher(term) {
  // The unfiltered lists let people manage every tab, including other profiles.
  if (!term) return () => true;
  const readers = state.readers ?? [];
  const privateTab = readers.some(tab => tab.current && tab.private);
  const actions = new Set(privateTab ? [] : fixtures(state));
  for (const tab of readers) {
    if (privateTab ? tab.private : inSearchProfile(tab)) actions.add('select-tab:' + tab.id);
  }
  return button => actions.has(button.dataset.action) && button.textContent.toLowerCase().includes(term);
}
const tabFilter = byId('tabFilter');
function filterTabs() {
  const matches = tabMatcher(tabFilter.value.trim().toLowerCase());
  const items = byId('list').children;
  let found = false;
  for (const item of items) {
    item.hidden = !matches(item.querySelector('.switch'));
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
  const matches = tabMatcher(term);
  let found = false;
  for (const button of allTabs.querySelectorAll('button')) {
    const hidden = !matches(button);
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
  // A folded group hides its tabs in the strip only.
  for (const [action, tab] of tabNodes) {
    const label = tab.firstElementChild;
    let button = rows.get(action);
    if (!button) {
      const icon = label.querySelector('use').getAttribute('href').slice(1);
      button = control(action, label.title, icon, label.querySelector('span:not(.tile)').textContent);
      button.querySelector('span').dir = 'auto';
      if (tab.classList.contains('asleep')) button.append(element('small', 'Asleep'));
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
function groupOf(tab) {
  return tab.group ? state.groups?.find(group => group.id === tab.group) : undefined;
}
const membersOf = group => state.readers.filter(tab => tab.group === group.id);
// A group is never told apart by its colour alone. Without a name it says how many tabs it has.
const groupLabel = group => plain(group.name).trim() || tabCount(group.count ?? membersOf(group).length);
let groupNodes = new Map();
let renaming = null, nameUntil = 0;
function showGroup(group, count) {
  let node = groupNodes.get(group.id);
  if (!node) {
    node = element('button', null, 'tabGroup');
    node.dataset.group = group.id;
    node.setAttribute('role', 'tab');
    node.setAttribute('aria-selected', 'false');
    node.setAttribute('aria-haspopup', 'menu');
    node.setAttribute('aria-keyshortcuts', 'Shift+F10 F2');
    const name = element('span');
    name.dir = 'auto';
    node.append(name, element('small'));
  }
  const label = groupLabel(group);
  const [name, number] = node.children;
  node.dataset.tint = group.colour;
  node.dataset.letter = Array.from(plain(group.name).trim())[0]?.toLocaleUpperCase() ?? count;
  if (name.textContent !== label) name.textContent = label;
  number.textContent = count;
  number.hidden = group.open || label === tabCount(count);
  node.title = (plain(group.name).trim() ? 'Group ' + label + ', ' + tabCount(count) : 'Group, ' + label);
  node.setAttribute('aria-label', node.title);
  node.setAttribute('aria-expanded', String(!!group.open));
  return node;
}
function foldGroup(group) {
  send((group.open ? 'group-fold:' : 'group-unfold:') + group.id);
}
function openGroup(group) {
  if (!group.open) send('group-unfold:' + group.id);
  const first = membersOf(group)[0];
  if (first) send('select-tab:' + first.id);
}
// The name changes where it stands. Enter or leaving the field keeps it, Escape does not.
function renameGroup(group) {
  const node = groupNodes.get(group.id);
  if (!node || renaming) return;
  const field = element('input', null, 'groupName');
  field.value = group.name ?? '';
  field.placeholder = 'Name of the group';
  field.setAttribute('aria-label', 'Name of the group');
  field.dir = 'auto';
  field.autocomplete = 'off';
  field.spellcheck = false;
  node.hidden = true;
  node.after(field);
  renaming = {id:group.id, field};
  reportChrome();
  const finish = (keep, back) => {
    if (renaming?.field !== field) return;
    if (keep && unfitName(field.value)) {
      field.setCustomValidity('Use up to 40 characters without hidden controls.');
      field.reportValidity();
      if (back) return;
      keep = false;
    }
    renaming = null;
    field.remove();
    node.hidden = false;
    reportChrome();
    if (back) node.focus({preventScroll:true});
    const name = field.value.trim();
    if (keep && name !== (group.name ?? '')) send('group-name:' + group.id + ':' + name);
  };
  field.oninput = () => field.setCustomValidity('');
  field.onblur = () => finish(true, false);
  field.onkeydown = event => {
    event.stopPropagation();
    if (event.isComposing || event.keyCode === 229 || !['Enter','Escape'].includes(event.key)) return;
    event.preventDefault();
    finish(event.key === 'Enter', true);
  };
  field.focus();
  field.select();
  revealTab(field);
}
function renderTabs(next) {
  if (tabMenu.classList.contains('open')) closePopup(true);
  const readers = next.readers ?? [];
  const previous = document.activeElement?.dataset?.action;
  const privateTab = readers.some(reader => reader.current && reader.private);
  const previousGroup = document.activeElement?.closest('#list');
  const focused = document.activeElement?.closest('#tabs .tab, #tabs .tabGroup');
  const selected = tabStrip.querySelector('.active');
  // Badges change the width of preceding tabs without resizing the strip itself.
  let moved = readers.some(reader => {
    const tab = tabNodes.get('select-tab:' + reader.id);
    return tab && (tab.classList.contains('split') !== !!reader.split ||
      tab.classList.contains('asleep') !== (!reader.loaded && !reader.blank) ||
      tab.classList.contains('pinned') !== !!reader.pinned);
  });
  const order = new Map();
  const heads = new Map();
  const strip = [];
  byId('list').replaceChildren();
  let loaded = next.loaded.length, unloaded = Number(next.unloaded);
  const icons = {Admin:'shield', Student:'cap', Guide:'book'};
  for (const name of fixtures(next)) {
    const guide = name === 'Guide';
    const asleep = guide && next.unloaded;
    if (!asleep && !next.loaded.includes(name)) continue;
    const current = name === next.active;
    addTab(order, name, icons[name], name, 'close-' + name, current, !asleep, asleep);
    strip.push(order.get(name));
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
    const name = hidden ? 'Private tab ' + (readers.filter(tab => tab.private).indexOf(reader) + 1) : prefix + (blank ? 'New tab' :
      reader.live || (asleep && reader.pageTitle) ? (nickname || reader.pageTitle || 'Session ' + id) + ' · ' + (reader.origin || reader.title) :
      nickname || reader.title);
    const icon = reader.private ? 'lock' : pinned ? 'pin' : 'globe';
    const tile = hidden || reader.private || blank ? null : siteTile(hostOf(reader.origin || reader.title));
    const label = (reader.live || (asleep && reader.pageTitle)) && !hidden ? (reader.private ? 'Private · ' : '') + tabText({...reader, label:nickname}) : name;
    const group = groupOf(reader);
    if (group && !heads.has(group.id)) {
      heads.set(group.id, showGroup(group, readers.filter(tab => tab.group === group.id).length));
      strip.push(heads.get(group.id));
      if (renaming?.id === group.id) strip.push(renaming.field);
    }
    addTab(order, name, icon, 'select-tab:' + id, 'close-tab:' + id, current, reader.loaded, asleep, label, hidden ? {...reader, muted:false, audible:false, failed:false} : reader, tile);
    strip.push(order.get('select-tab:' + id));
    if (!next.resources) return;
    const status = hidden ? 'Switch to manage' : reader.local ? 'Temporary local project · ' + reader.origin :
      blank ? 'New tab' : asleep ? sleepWords(reader) + ' · select to wake' : (pinned ? 'Pinned · ' : '') + (current ? 'Selected' : 'Background');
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
  const fresh = [...heads.keys()].find(id => !groupNodes.has(id));
  tabNodes = order;
  groupNodes = heads;
  if (renaming && !heads.has(renaming.id)) renaming = null;
  for (const node of Array.from(tabStrip.children)) if (!strip.includes(node)) node.remove();
  let cursor = tabStrip.firstElementChild;
  for (const tab of strip) {
    if (tab !== cursor) {
      tabStrip.insertBefore(tab, cursor);
      moved = true;
    } else cursor = cursor.nextElementSibling;
  }
  const active = tabStrip.querySelector('.active');
  const target = (focused?.isConnected && !focused.hidden && active === selected ? focused : active) || tabStrip.firstElementChild;
  const stop = target?.querySelector('.label') ?? target;
  for (const tab of tabStrip.querySelectorAll('[role="tab"]')) {
    const index = tab === stop ? '0' : '-1';
    if (tab.getAttribute('tabindex') !== index) tab.setAttribute('tabindex', index);
  }
  if (focused && !target?.contains(document.activeElement)) stop?.focus({preventScroll:true});
  // A new group asks for its name at once.
  if (fresh && performance.now() < nameUntil) renameGroup(groupOf({group:fresh}));
  if (moved || selected !== active) revealTab(target);
  if (popup === allTabs) {
    renderAllTabs();
    reportChrome();
  }
}
// Keep the tab strip and session controls accurate through a background
// redirect without refreshing the foreground page, review or address field.
window.updateTab = ({id, origin, title = null, audible = false, failed = false, groups, canSuspend}) => {
  // How many addresses of a group are shortened changes with its pages.
  if (state && groups) state.groups = groups;
  const page = state?.readers?.find(reader => reader.id === id);
  if (!page?.live || !origin) return;
  if (page.private && !page.current) {
    if (state.active === 'Web' && state.split === id) {
      page.origin = origin;
      renderSplit();
      reportChrome();
    }
    return;
  }
  if (origin === page.origin && title === (page.pageTitle ?? null) && audible === !!page.audible && failed === !!page.failed &&
    (canSuspend === undefined || canSuspend === page.canSuspend)) return;
  if (canSuspend !== undefined) page.canSuspend = canSuspend;
  page.origin = page.title = origin;
  page.pageTitle = title;
  page.audible = audible;
  page.failed = failed;
  renderTabs(state);
  renderSplit();
  // The compact line names the sites of both pages.
  if (state.view?.compact) reportChrome();
};
function newGroup(...tabs) {
  nameUntil = performance.now() + 2000;
  send('group-new:' + tabs.join(':'));
}
// Only kept websites and new tabs can share a group. Pinning takes a tab out.
const canGroup = tab => !!state.groups && !tab.private && !tab.local && !tab.pinned;
// The tab after the last one of a group, where its next member or a tab that leaves it goes.
function afterGroup(group, moving) {
  const others = state.readers.filter(tab => tab !== moving);
  return others[others.findLastIndex(tab => tab.group === group.id) + 1]?.id ?? 'end';
}
function groupItems(reader, item) {
  if (!canGroup(reader)) return;
  const own = groupOf(reader);
  item(() => newGroup(reader.id), 'New group with this tab', 'group');
  for (const group of state.groups) {
    const profile = membersOf(group)[0]?.profile;
    if (group === own || (profile && reader.profile && profile !== reader.profile)) continue;
    const button = item('move-tab:' + reader.id + ':' + afterGroup(group, reader) + ':' + group.id, 'Move to ' + groupLabel(group), 'group');
    button.dataset.tint = group.colour;
  }
  if (own) item('move-tab:' + reader.id + ':' + afterGroup(own, reader) + ':none', 'Take out of the group', 'minus');
}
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
  const item = menuItem;
  if (reader) {
    const {id, loaded, live, local, muted, pinned} = reader;
    const visible = sessionVisible(reader, current?.private);
    if (visible && loaded) {
      item('duplicate-tab:' + id, local ? 'Open another session' : 'Duplicate tab', 'copy');
      if (live) item('mute-tab:' + id, muted ? 'Unmute tab' : 'Mute tab', muted ? 'speaker' : 'silent');
      if (canSleep(reader) && !reader.private) item('suspend-tab:' + id, 'Put to sleep', 'minus', 'Put to sleep · It wakes when you select it. Text you typed there can be lost');
    } else if (visible && !reader.blank && !loaded && !reader.private) {
      item('wake-tab:' + id, 'Wake tab', 'refresh');
    }
    const site = !current?.private && awakeSite(reader);
    if (site) {
      const on = state.awake.sites.includes(site);
      item((on ? 'awake-off:' : 'awake-on:') + site, on ? 'Let this site sleep' : 'Keep this site awake', 'moon', on ? 'Let ' + site + ' sleep' : 'Keep ' + site + ' awake');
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
    const turn = vertical() ? 'upright' : '';
    if (index && readers[index - 1].pinned === pinned) item('left-tab:' + id, turn ? 'Move up' : 'Move left', 'arrow').className = turn;
    if (index + 1 < readers.length && readers[index + 1].pinned === pinned) {
      item('right-tab:' + id, turn ? 'Move down' : 'Move right', 'arrow').className = 'reverse ' + turn;
    }
    if (canGroup(reader)) {
      tabMenu.append(element('hr'));
      groupItems(reader, item);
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
      group(readers.slice(index + 1), vertical() ? 'Close tabs below' : 'Close tabs to the right');
    }
  }
  item(anchor.closest('.tab').querySelector('.close').dataset.action, 'Close tab', 'cross', 'Close tab (Delete)').append(element('kbd', 'Delete'));
  if (canStandAside()) {
    tabMenu.append(element('hr'));
    const side = state.view.side;
    item(() => setView('side', !side), side ? 'Tabs at the top' : 'Tabs at the side', 'side');
    if (side && wideEnough()) item(() => setView('rail', !state.view.rail), state.view.rail ? 'Show the names' : 'Only symbols', 'side');
  }
  openPopup(tabMenu, anchor);
}
// One line of the menu of a tab or a group. What it does is a command, a few of them, or a step of this page.
function menuItem(action, text, icon, hint = text) {
  const command = typeof action === 'string';
  const button = control(command ? action : null, hint, icon, text);
  button.setAttribute('role', 'menuitem');
  button.tabIndex = -1;
  button.onclick = click => {
    click.stopPropagation();
    if (!tabMenu.classList.contains('open') || !tabMenu.contains(button)) return;
    closePopup(true);
    if (command) send(action);
    else if (Array.isArray(action)) action.forEach(send);
    else action();
  };
  tabMenu.append(button);
  return button;
}
const tints = {grey:'Grey', blue:'Blue', red:'Red', orange:'Orange', green:'Green', purple:'Purple', pink:'Pink', cyan:'Cyan'};
function showGroupMenu(anchor) {
  if (tabMenu.classList.contains('open')) closePopup();
  const group = groupOf({group:anchor.dataset.group});
  if (!group) return;
  tabMenu.replaceChildren();
  const colours = element('div', null, 'tints');
  colours.setAttribute('role', 'group');
  colours.setAttribute('aria-label', 'Colour');
  tabMenu.append(colours);
  for (const [value, name] of Object.entries(tints)) {
    const choice = menuItem('group-colour:' + group.id + ':' + value, '', '', name);
    choice.setAttribute('role', 'menuitemradio');
    choice.setAttribute('aria-checked', String(value === group.colour));
    choice.dataset.tint = value;
    colours.append(choice);
  }
  menuItem(() => renameGroup(group), 'Rename group', 'pen').append(element('kbd', 'F2'));
  menuItem((group.open ? 'group-fold:' : 'group-unfold:') + group.id, group.open ? 'Fold group' : 'Unfold group', 'group');
  const parts = stripParts();
  const index = parts.findIndex(part => part.group === group.id);
  const turn = vertical() ? 'upright' : '';
  if (index > 0) menuItem('group-left:' + group.id, turn ? 'Move up' : 'Move left', 'arrow').className = turn;
  if (index + 1 < parts.length) menuItem('group-right:' + group.id, turn ? 'Move down' : 'Move right', 'arrow').className = 'reverse ' + turn;
  tabMenu.append(element('hr'));
  menuItem('group-ungroup:' + group.id, 'Ungroup', 'minus', 'Ungroup · The tabs stay open');
  const short = group.shortened || 0;
  menuItem('group-keep:' + group.id, 'Close and keep', 'shelf', 'Close and keep · The group waits on the new tab page');
  // Before the choice, because the closed pages are gone then.
  if (short) tabMenu.append(element('p', short === 1 ? 'One tab comes back at the start page of its site or without the end of its address.' :
    short + ' tabs come back at the start page of their site or without the end of their address.'));
  menuItem('group-close:' + group.id, 'Close group', 'cross', 'Close group and its tabs');
  openPopup(tabMenu, anchor);
}
// The engine's own menu would offer to go back or load the toolbar again.
document.addEventListener('contextmenu', event => {
  if (!event.target.closest?.('input, textarea')) event.preventDefault();
});
tabStrip.addEventListener('contextmenu', event => {
  const group = event.target.closest('.tabGroup');
  const anchor = event.target.closest('.tab')?.querySelector('.label');
  if (!group && !anchor) return;
  event.preventDefault();
  if (group) showGroupMenu(group);
  else showTabMenu(anchor);
});
tabStrip.addEventListener('click', event => {
  const group = groupOf({group:event.target.closest('.tabGroup')?.dataset.group});
  if (group) foldGroup(group);
});
tabStrip.addEventListener('keydown', event => {
  if (event.isComposing || event.altKey || event.ctrlKey || event.metaKey) return;
  const tab = event.target.closest('[role="tab"]');
  if (!tab) return;
  if (event.key === 'ContextMenu' || (event.shiftKey && event.key === 'F10')) {
    event.preventDefault();
    if (tab.dataset.group) showGroupMenu(tab);
    else showTabMenu(tab);
    return;
  }
  if (event.key === 'F2' && tab.dataset.group) {
    event.preventDefault();
    renameGroup(groupOf({group:tab.dataset.group}));
    return;
  }
  if (event.key === 'Delete' && !tab.dataset.group) {
    event.preventDefault();
    if (!event.repeat) tab.closest('.tab').querySelector('.close').click();
    return;
  }
  const tabs = Array.from(tabStrip.querySelectorAll('[role="tab"]')).filter(node => !node.closest('[hidden]'));
  const index = tabs.indexOf(tab);
  if (index < 0 || !tabs.length) return;
  let nextIndex = -1;
  if (event.key === (vertical() ? 'ArrowDown' : 'ArrowRight')) nextIndex = (index + 1) % tabs.length;
  else if (event.key === (vertical() ? 'ArrowUp' : 'ArrowLeft')) nextIndex = (index - 1 + tabs.length) % tabs.length;
  else if (event.key === 'Home') nextIndex = 0;
  else if (event.key === 'End') nextIndex = tabs.length - 1;
  if (nextIndex < 0) return;
  event.preventDefault();
  tabStrip.querySelector('[role="tab"][tabindex="0"]').tabIndex = -1;
  tabs[nextIndex].tabIndex = 0;
  tabs[nextIndex].focus({preventScroll:true});
  revealTab(tabs[nextIndex].closest('.tab, .tabGroup'));
});
tabStrip.addEventListener('auxclick', event => {
  if (event.button !== 1) return;
  event.preventDefault();
  event.target.closest('.tab')?.querySelector('.close')?.click();
});
tabStrip.addEventListener('wheel', event => {
  if (vertical() || event.ctrlKey || event.shiftKey || event.deltaX || !event.deltaY || tabStrip.scrollWidth <= tabStrip.clientWidth) return;
  event.preventDefault();
  const unit = event.deltaMode === 1 ? 16 : event.deltaMode === 2 ? tabStrip.clientWidth : 1;
  tabStrip.scrollLeft += event.deltaY * unit;
}, {passive:false});
// Keep titles and addresses out of system drag payloads, including on hosts that block file drops.
let drag, suppressClick = false;
document.addEventListener('pointerdown', event => {
  suppressClick = false;
  const button = event.target.closest('#tabs .label[data-action^="select-tab:"],#tabs .tabGroup,button[data-bookmark]');
  if (!button || event.button !== 0 || event.pointerType === 'touch') return;
  button.setPointerCapture(event.pointerId);
  drag = {pointer:event.pointerId, x:event.clientX, y:event.clientY, button, source:button.closest('.tab') ?? button};
});
// What stands in the strip and can move as one: a tab, or a group with all its tabs. Pinned tabs keep their own place.
function stripParts() {
  const parts = [];
  for (const tab of state.readers) {
    if (tab.pinned || (tab.group && parts.at(-1)?.group === tab.group)) continue;
    parts.push(groupOf(tab) ? {group:tab.group} : {tab:tab.id});
  }
  return parts;
}
// Where a dragged part would go: the node to mark, the edge, and the commands for it.
function dropPlace(source, event) {
  const hit = document.elementFromPoint(event.clientX, event.clientY);
  if (source.dataset.bookmark) {
    const node = hit?.closest('button[data-bookmark]');
    return node && node !== source ? {node, edge:'drop-target', commands:['move-bookmark:' + source.dataset.bookmark + ':' + node.dataset.bookmark]} : null;
  }
  let node = hit?.closest('#tabs .tab, #tabs .tabGroup');
  // Past the last tab, a tab leaves the last group.
  const past = !node && !!hit?.closest('#tabs, nav') && !hit.closest('button');
  if (past) node = tabStrip.lastElementChild;
  if (!node || node === source) return null;
  const idOf = item => item.querySelector('.label')?.dataset.action.match(/^select-tab:(.+)/)?.[1];
  const box = node.getBoundingClientRect();
  const part = past ? 1 : vertical() ? (event.clientY - box.top) / box.height : (event.clientX - box.left) / box.width;
  const edge = part < .5 ? 'drop-before' : 'drop-after';
  const over = node.dataset.group ?? state.readers.find(tab => tab.id === idOf(node))?.group ?? null;
  if (source.dataset.group) {
    const parts = stripParts();
    const from = parts.findIndex(item => item.group === source.dataset.group);
    const to = parts.findIndex(item => over ? item.group === over : item.tab === idOf(node));
    if (from < 0 || to < 0 || from === to) return null;
    return {node, edge:to < from ? 'drop-before' : 'drop-after', commands:Array(Math.abs(to - from)).fill((to < from ? 'group-left:' : 'group-right:') + source.dataset.group)};
  }
  const id = idOf(source);
  const moving = state.readers.find(tab => tab.id === id);
  const target = state.readers.find(tab => tab.id === idOf(node));
  if (!moving || (!target && !node.dataset.group) || (target?.pinned ?? false) !== moving.pinned) return null;
  const joins = canGroup(moving);
  const others = state.readers.filter(tab => tab !== moving);
  const place = (before, group, edge, node) => {
    const now = state.readers[state.readers.indexOf(moving) + 1]?.id ?? 'end';
    return before === now && (moving.group ?? null) === group ? null : {node, edge, commands:['move-tab:' + id + ':' + before + ':' + (group ?? 'none')]};
  };
  if (node.dataset.group) {
    const members = others.filter(tab => tab.group === over);
    if (part < .3 || !joins) return place(members[0]?.id ?? 'end', null, 'drop-before', node);
    const group = groupOf({group:over});
    return place(group.open ? members[0]?.id ?? 'end' : afterGroup(group, moving), over, 'drop-target', node);
  }
  const next = others[others.indexOf(target) + 1]?.id ?? 'end';
  if (past) return place('end', null, edge, node);
  if (joins && canGroup(target) && part > .3 && part < .7 && (!over || over !== moving.group)) {
    return over ? place(next, over, 'drop-target', node) : {node, edge:'drop-target', join:[id, target.id]};
  }
  // A tab that cannot join goes past the group, never into the middle of it.
  if (over && !joins) return null;
  return place(edge === 'drop-before' ? target.id : next, over, edge, node);
}
function markDrop(place) {
  for (const node of document.querySelectorAll('.drop-before,.drop-after,.drop-target')) node.classList.remove('drop-before', 'drop-after', 'drop-target');
  place?.node.classList.add(place.edge);
}
document.addEventListener('pointermove', event => {
  if (!drag || event.pointerId !== drag.pointer) return;
  if (!suppressClick && Math.hypot(event.clientX - drag.x, event.clientY - drag.y) < 5) return;
  suppressClick = true;
  const {source} = drag;
  source.classList.add('dragging');
  markDrop(dropPlace(source, event));
  // Near an end of the strip, the hidden tabs come closer.
  if (source.dataset.bookmark) return;
  const box = tabStrip.getBoundingClientRect();
  const [at, start, end, place] = vertical() ? [event.clientY, box.top, box.bottom, 'scrollTop'] : [event.clientX, box.left, box.right, 'scrollLeft'];
  if (at < start + 24) tabStrip[place] -= 12;
  else if (at > end - 24) tabStrip[place] += 12;
});
function finishDrag(event) {
  if (!drag || event.pointerId !== drag.pointer) return;
  const {source, button} = drag;
  drag = null;
  source.classList.remove('dragging');
  markDrop(null);
  if (event.type !== 'pointerup' || !source.isConnected) return;
  // Capture routes even an outside release back to the original button.
  if (!suppressClick) {
    suppressClick = !button.contains(document.elementFromPoint(event.clientX, event.clientY));
    return;
  }
  const place = dropPlace(source, event);
  if (place?.join) newGroup(...place.join);
  else place?.commands.forEach(send);
}
for (const type of ['pointerup','pointercancel','lostpointercapture']) document.addEventListener(type, finishDrag);
document.addEventListener('click', event => {
  if (!suppressClick || !event.detail) return;
  suppressClick = false;
  event.stopPropagation();
  event.preventDefault();
}, true);
