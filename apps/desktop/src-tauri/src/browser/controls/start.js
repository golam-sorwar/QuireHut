const shortcut = byId('shortcutEditor');
const shortcutAddress = byId('shortcutAddress');
function editShortcut(entry) {
  byId('shortcutHeading').textContent = entry ? 'Edit bookmark' : 'Add bookmark';
  shortcutAddress.value = entry?.url ?? '';
  shortcutAddress.setCustomValidity('');
  byId('saveShortcut').onclick = () => {
    const url = shortcutAddress.value.trim();
    if (!url.startsWith('https://') || /\s/.test(url) || new TextEncoder().encode(url).length > 4096) {
      shortcutAddress.setCustomValidity('Enter one public address starting with https://.');
      shortcutAddress.reportValidity();
      return;
    }
    shortcut.close();
    send((entry ? 'edit-bookmark:' + entry.id + ':' : 'add-bookmark:') + url);
  };
  showOverlay(shortcut);
  shortcutAddress.focus();
  shortcutAddress.select();
}
shortcutAddress.oninput = () => shortcutAddress.setCustomValidity('');
shortcutAddress.onkeydown = event => {
  if (event.key !== 'Enter' || event.isComposing || event.keyCode === 229) return;
  event.preventDefault();
  if (!event.repeat) byId('saveShortcut').click();
};
byId('cancelShortcut').onclick = () => shortcut.close();
byId('addShortcut').onclick = byId('addBookmark').onclick = () => editShortcut();
function bookmarkActions(button, entry) {
  if (state.library.readOnly) return;
  button.dataset.bookmark = entry.id;
  button.oncontextmenu = event => {
    event.preventDefault();
    const menu = byId('bookmarkMenu');
    const edit = control(null,'Edit bookmark','pen','Edit bookmark');
    edit.onclick = () => editShortcut(entry);
    menu.replaceChildren(edit);
    const entries = state.library.bookmarks;
    const index = entries.findIndex(item => item.id === entry.id);
    for (const [target,label] of [[entries[index-1],'Move earlier'],[entries[index+1],'Move later']]) {
      if (target) menu.append(control('move-bookmark:' + entry.id + ':' + target.id,label,'arrow',label,target === entries[index+1] ? 'reverse' : ''));
    }
    menu.append(control('forget-bookmark:' + entry.id,'Remove bookmark','cross','Remove bookmark'));
    openPopup(menu,button);
  };
  button.onkeydown = event => {
    if (event.key === 'ContextMenu' || (event.shiftKey && event.key === 'F10')) button.oncontextmenu(event);
  };
}
function startLinks(id, visible, kind, entries) {
  const section = byId(id);
  const links = section.querySelector('.links') ?? section;
  links.replaceChildren();
  section.hidden = !visible || !entries?.length;
  if (section.hidden) return;
  // A short shelf, with the full collection always in Library. No favicon fetches.
  for (const {id, url} of entries.slice(0, section === links ? 12 : kind === 'bookmark' ? 8 : 4)) {
    const label = url.replace(/^https?:\/\//, '').replace(/\/$/, '');
    const visit = control('visit-' + kind + ':' + id, 'Open ' + url, kind === 'bookmark' ? 'star' : 'restore', label);
    const tile = kind === 'bookmark' && siteTile(hostOf(url));
    if (tile) {
      const letter = element('span', null, 'tile');
      letter.setAttribute('aria-hidden', 'true');
      showTile(letter, tile);
      visit.querySelector('svg').replaceWith(letter);
    }
    visit.dir = 'ltr';
    if (kind === 'bookmark') bookmarkActions(visit, {id,url});
    links.append(visit);
  }
}
// Kept groups come back asleep, and the last closed tabs one by one. Nothing here asks the internet for a picture.
function startPlaces(id, entries) {
  const section = byId(id);
  const links = section.querySelector('.links');
  const focused = Array.from(links.children).findIndex(entry => entry.contains(document.activeElement));
  section.hidden = !entries.length;
  links.replaceChildren(...entries);
  if (focused < 0) return;
  const near = entries[Math.min(focused, entries.length - 1)];
  if (near) (near.querySelector('button') ?? near).focus({preventScroll:true});
  else if (!pageInFront()) focusAddress();
}
function keptGroup(group) {
  const label = groupLabel(group);
  const card = control('group-open:' + group.id, 'Open group ' + label + ', ' + tabCount(group.count), null, label, 'kept');
  card.dataset.tint = group.colour;
  card.querySelector('span').dir = 'auto';
  const sites = element('small', group.sites?.join(', ') || tabCount(group.count));
  sites.dir = 'ltr';
  card.append(sites);
  // Forgetting takes two steps, because nothing brings the group back.
  card.setAttribute('aria-haspopup', 'menu');
  card.setAttribute('aria-keyshortcuts', 'Shift+F10');
  const more = control(null, 'More for group ' + label, 'dots', null, 'icon');
  more.onclick = event => {
    event.stopPropagation();
    byId('bookmarkMenu').replaceChildren(control('group-forget:' + group.id, 'Remove the kept group ' + label, 'trash', 'Remove group'));
    openPopup(byId('bookmarkMenu'), more);
  };
  card.oncontextmenu = event => {
    event.preventDefault();
    more.click();
  };
  const place = element('div', null, 'keptPlace');
  place.append(card, more);
  return place;
}
function renderStart(next, visible, fresh) {
  const examples = byId('examples');
  examples.replaceChildren();
  if (visible && next.examples) examples.append(byId('fixtures').content.cloneNode(true));
  const privateTab = next.readers?.some(tab => tab.current && tab.private);
  byId('manageLibrary').hidden = !!next.library?.hidden || !!privateTab;
  byId('settingsNotice').textContent = next.resourceNotice || (next.theme === 'contrast' ? 'High contrast follows QuireHut.' : '');
  byId('browserTheme').disabled = next.theme === 'contrast';
  byId('browserTheme').value = next.browserTheme ?? 'app';
  for (const id of ['blankStart','bookmarksBar','pinWriting']) byId(id).checked = !!next[id];
  renderViewChoices(next);
  if (next.searchEngine && engine.value !== next.searchEngine) {
    engine.value = next.searchEngine;
    showEngine();
  }
  byId('addBookmark').hidden = !next.library?.available || !!next.library.readOnly;
  byId('addShortcut').hidden = byId('addBookmark').hidden || next.showFavorites === false;
  startLinks('bookmarkShelf', next.bookmarksBar && !privateTab && !next.readers?.some(tab => tab.current && tab.local), 'bookmark', next.library?.bookmarks);
  byId('showFavorites').checked = next.showFavorites !== false;
  byId('showRecent').checked = !!next.showRecent;
  byId('reopenTabs').checked = !!next.session?.enabled;
  // Even if the saved list is protected, the person can still opt out.
  byId('reopenTabs').disabled = next.session?.available === false && !next.session.enabled;
  byId('reopenHelp').textContent = next.session?.available === false
    ? 'Saving tabs is unavailable. Check the Browser data folder and reopen Browser.'
    : 'Offering open tabs keeps their addresses on this device after Browser closes. Private tabs are left out. A page with private details in its address reopens at the start page of its site.';
  if (settings.open) settingsSearch.oninput();
  startLinks('favoriteLinks', visible && next.showFavorites !== false, 'bookmark', next.library?.bookmarks);
  startLinks('recentLinks', visible && !privateTab && next.showRecent && next.library?.recording, 'history', next.library?.history);
  // Also on a blank new tab, because nothing else shows or removes them.
  startPlaces('keptGroups', fresh ? (next.keptGroups ?? []).map(keptGroup) : []);
  startPlaces('closedTabs', visible && !privateTab ? (next.closed ?? []).map(({n, label}) => {
    const link = control('reopen-closed:' + n, 'Open again: ' + plain(label), 'restore', plain(label));
    link.querySelector('span').dir = 'auto';
    return link;
  }) : []);
}
// A choice that this computer or engine cannot keep is not offered.
function renderViewChoices(next) {
  const {side, rail, compact} = next.view ?? {};
  for (const [id, on, shown] of [['sideTabs', side, canStandAside()], ['sideRail', rail, canStandAside() && side], ['compactView', compact, !!next.view]]) {
    byId(id).checked = !!on;
    byId(id).parentElement.hidden = !shown;
  }
  byId('compactHelp').hidden = !next.view;
  byId('sleepAfter').value = next.sleepAfter ?? 'off';
  byId('sleepAfter').parentElement.hidden = byId('sleepHelp').hidden = !next.canSleep;
  const sites = next.awake?.sites ?? [];
  const list = byId('awakeSites');
  const held = list.contains(document.activeElement);
  list.hidden = !sites.length;
  list.firstElementChild.textContent = next.canSleep ? 'Kept awake' : 'Saved sleep exceptions';
  list.lastElementChild.replaceChildren(...sites.map(host => {
    const row = element('div', null, 'row');
    const name = element('span', host);
    name.dir = 'ltr';
    const remove = element('button', 'Remove');
    remove.setAttribute('aria-label', 'Remove sleep exception for ' + host);
    remove.onclick = () => send('awake-off:' + host);
    row.append(name, remove);
    return row;
  }));
  if (held) (list.querySelector('button') ?? byId(next.canSleep ? 'sleepAfter' : 'compactView')).focus();
}
for (const [id, part] of [['sideTabs','side'], ['sideRail','rail'], ['compactView','compact']]) {
  byId(id).onchange = () => send(viewCommands[part][byId(id).checked ? 0 : 1]);
}
byId('sleepAfter').onchange = () => send('sleep:' + byId('sleepAfter').value);
for (const [id, key] of [['showFavorites','favorites'], ['showRecent','recent'], ['reopenTabs','reopen'], ['blankStart','blank'], ['bookmarksBar','shelf'], ['pinWriting','pin-writing']]) {
  byId(id).onchange = () => send(key + (byId(id).checked ? '-on' : '-off'));
}
const approvalActions = ['local', 'outside', 'search-review'];
function setApproval(allowed) {
  for (const action of approvalActions) byId(action).disabled = !allowed || byId(action).hidden;
}
for (const action of approvalActions) {
  byId(action).addEventListener('click', () => {
    const nav = state.nav;
    if (byId(action).disabled || byId('review').hidden || address.value !== nav.review || !nav.review || nav.loading) return;
    setApproval(false);
    send(action + ':' + nav.serial);
  });
}
