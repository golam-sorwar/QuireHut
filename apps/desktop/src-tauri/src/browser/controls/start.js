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
  for (const {id, url} of entries.slice(0, section === links ? 12 : 4)) {
    const label = url.replace(/^https?:\/\//, '').replace(/\/$/, '');
    const visit = control('visit-' + kind + ':' + id, 'Review ' + url, kind === 'bookmark' ? 'star' : 'restore', label);
    visit.dir = 'ltr';
    if (kind === 'bookmark') bookmarkActions(visit, {id,url});
    links.append(visit);
  }
}
function renderStart(next, visible) {
  const examples = byId('examples');
  examples.replaceChildren();
  if (visible && next.examples) examples.append(byId('fixtures').content.cloneNode(true));
  const privateTab = next.readers?.some(tab => tab.current && tab.private);
  byId('manageLibrary').hidden = !!privateTab;
  byId('settingsNotice').textContent = next.resourceNotice || (next.theme === 'contrast' ? 'High contrast follows QuireHut.' : '');
  byId('browserTheme').disabled = next.theme === 'contrast';
  byId('browserTheme').value = next.browserTheme ?? 'app';
  byId('readerWidth').value = next.readerWidth ?? 'normal';
  byId('readerSpacing').value = next.readerSpacing ?? 'normal';
  for (const id of ['blankStart','bookmarksBar','pinWriting']) byId(id).checked = !!next[id];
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
    : 'Offering open tabs keeps their addresses on this device after Browser closes. Private tabs, interactive sites and addresses with private details are left out.';
  if (settings.open) settingsSearch.oninput();
  startLinks('favoriteLinks', visible && next.showFavorites !== false, 'bookmark', next.library?.bookmarks);
  startLinks('recentLinks', visible && next.showRecent && next.library?.recording, 'history', next.library?.history);
}
for (const [id, key] of [['showFavorites','favorites'], ['showRecent','recent'], ['reopenTabs','reopen'], ['blankStart','blank'], ['bookmarksBar','shelf'], ['pinWriting','pin-writing']]) {
  byId(id).onchange = () => send(key + (byId(id).checked ? '-on' : '-off'));
}
const openingActions = ['browse','fresh','read','local','outside'];
const approvalActions = [...openingActions, 'search-review'];
function setApproval(allowed) {
  approvalAllowed = allowed;
  for (const action of approvalActions) byId(action).disabled = !allowed || byId(action).hidden;
  if (!allowed && !byId('review').hidden && !sendStudio.hidden) renderArticle();
}
for (const action of approvalActions) {
  byId(action).addEventListener('click', () => {
    const nav = state.nav;
    if (byId(action).disabled || byId('review').hidden || address.value !== nav.review || !nav.review || nav.loading) return;
    setApproval(false);
    send(action + ':' + nav.serial);
  });
}
