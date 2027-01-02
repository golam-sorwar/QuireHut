const sessionEditor = byId('sessionEditor');
const sessionName = byId('sessionName');
const resetSession = byId('resetSession');
function sessionVisible(reader, privateTab) {
  return reader.current || (!privateTab && !reader.private);
}
function editableSession(id) {
  if (!state?.resources) return;
  const reader = state.readers.find(tab => tab.id === id);
  if (reader?.loaded && (reader.live || reader.local) &&
      sessionVisible(reader, state.readers.some(tab => tab.current && tab.private))) return reader;
}
const running = download => download?.phase === 'receiving' || download?.phase === 'verifying';
function sessionBusy(reader) {
  return Array.isArray(reader.downloads) && reader.downloads.some(running);
}
function endSessionEdit() {
  const id = sessionEditor.dataset.id;
  delete sessionEditor.dataset.id;
  sessionEditor.close();
  sessionName.value = sessionName.placeholder = '';
  byId('resetWait').hidden = true;
  byId('sessionTitle').querySelector('span').textContent = '';
  byId('sessionOrigin').textContent = byId('sessionError').textContent = '';
  byId('list').querySelector('[data-session="' + id + '"]')?.focus({preventScroll:true});
}
function syncSession() {
  if (!sessionEditor.open) return;
  const reader = editableSession(sessionEditor.dataset.id);
  if (!reader || byId('sessionOrigin').textContent !== (reader.origin || reader.title)) return endSessionEdit();
  resetSession.disabled = sessionBusy(reader);
  byId('resetWait').hidden = !resetSession.disabled;
}
function manageSession(id) {
  const reader = editableSession(id);
  if (!reader || sessionEditor.open) return;
  sessionEditor.dataset.id = id;
  byId('sessionTitle').querySelector('span').textContent = reader.live ? 'Tab ' + id : (reader.private ? 'Private' : 'Temporary') + ' session ' + id;
  // The cookies of a website belong to its profile, which is erased from the profile menu.
  resetSession.parentElement.hidden = !!reader.live;
  byId('sessionOrigin').textContent = reader.origin || reader.title;
  sessionName.placeholder = 'Session ' + id;
  sessionName.value = reader.label || '';
  sessionEditor.showModal();
  syncSession();
  sessionName.focus();
  sessionName.select();
}
sessionEditor.oncancel = event => {
  event.preventDefault();
  endSessionEdit();
};
byId('cancelSession').onclick = endSessionEdit;
resetSession.onclick = () => {
  const reader = editableSession(sessionEditor.dataset.id);
  if (!reader || sessionBusy(reader)) return;
  endSessionEdit();
  send('reset-tab:' + reader.id);
};
sessionName.oninput = () => byId('sessionError').textContent = '';
sessionName.onpaste = event => {
  const value = event.clipboardData?.getData('text/plain');
  if (value === undefined || /[\r\n]/.test(value)) {
    event.preventDefault();
    byId('sessionError').textContent = 'Paste a single line.';
  }
};
sessionName.onkeydown = event => {
  if (!event.isComposing && event.key === 'Enter') {
    event.preventDefault();
    byId('saveSession').click();
  }
};
// The program refuses the same names.
function unfitName(text) {
  const name = text.trim();
  return name.length > 80 || Array.from(name).length > 40 || /[\u0000-\u001f\u007f-\u009f\u061c\u200b\u200e\u200f\u2028-\u202e\u2066-\u206f\ufeff]/.test(text);
}
byId('saveSession').onclick = () => {
  const reader = editableSession(sessionEditor.dataset.id);
  if (!reader) return;
  const label = sessionName.value.trim();
  if (unfitName(sessionName.value)) {
    byId('sessionError').textContent = 'Use up to 40 characters without hidden controls.';
    sessionName.focus();
    return;
  }
  endSessionEdit();
  send('label-tab:' + reader.id + ':' + label);
};
const downloadButton = byId('downloadButton');
const downloadPanel = byId('downloads');
const downloadLabels = {receiving:'Downloading', verifying:'Checking', done:'Done', failed:'Failed', cancelled:'Cancelled'};
// A file that has not begun, or a page that is being saved, has no size yet.
const phaseWords = ({phase, bytes}) => phase === 'receiving' && !bytes ? 'Preparing' : downloadLabels[phase];
// These words are also for a saved page, which has no link to choose again.
const noLink = /^(This page|This file|Your Downloads folder) /;
const downloadRows = new Map();
// Downloads seen since this window opened. A new one opens the panel once.
const seenDownloads = new Set();
let displaySize;
function downloadName(download) {
  return plain(download.name) || 'Download';
}
function downloadSize(bytes) {
  const units = ['B','KiB','MiB','GiB','TiB'];
  let unit = 0;
  while (bytes >= 1024 && unit < units.length - 1) {
    bytes /= 1024;
    unit++;
  }
  displaySize ??= new Intl.NumberFormat(undefined, {maximumFractionDigits:1});
  return displaySize.format(bytes) + ' ' + units[unit];
}
// A private tab's downloads show only while it is in front, and no others then.
function visibleDownloads() {
  const readers = state?.readers ?? [];
  const current = readers.find(reader => reader.current);
  const list = [];
  if (state?.siteSelection) return list;
  for (const reader of readers) {
    if (!reader.live || !Array.isArray(reader.downloads) || ((current?.private || reader.private) && reader !== current)) continue;
    for (const download of reader.downloads) {
      if (download && Object.hasOwn(downloadLabels, download.phase)) list.push({tab:reader.id, download});
    }
  }
  return list;
}
function newDownloadRow(key) {
  const row = element('div',null,'transfer');
  const name = element('strong');
  name.dir = 'auto';
  const detail = element('small');
  const origin = element('span');
  origin.dir = 'ltr';
  const phase = element('span');
  phase.setAttribute('role','status');
  const size = element('span');
  detail.append(origin, ' · ', phase, size);
  const progress = element('progress');
  const message = element('p');
  const tools = element('div',null,'tools');
  const action = element('button');
  const open = element('button', 'Open in QuireHut');
  const dismiss = element('button', 'Dismiss');
  tools.append(open, action, dismiss);
  row.append(name,detail,progress,message,tools);
  const parts = {row,name,origin,phase,size,progress,message,open,action,dismiss};
  downloadRows.set(key,parts);
  return parts;
}
function renderDownloadButton(list) {
  const active = list.filter(({download}) => running(download));
  const failed = list.some(({download}) => download.phase === 'failed');
  let bytes = 0, total = 0, known = active.length > 0;
  for (const {download} of active) {
    bytes += Number(download.bytes) || 0;
    if (download.total > 0 && download.phase === 'receiving') total += download.total;
    else known = false;
  }
  const share = known && total ? Math.min(100, Math.floor(bytes / total * 100)) : null;
  downloadButton.hidden = !list.length;
  const current = state?.readers?.find(reader => reader.current);
  const latest = current?.downloads?.at(-1);
  byId('pdfStatus').textContent = (latest?.pdf || /\.pdf$/i.test(latest?.name)) && list.some(item => item.download === latest)
    ? (latest.phase === 'done' ? 'PDF saved' : 'PDF · ' + phaseWords(latest)) : '';
  downloadButton.classList.toggle('running', active.length > 0);
  downloadButton.classList.toggle('failed', failed && !active.length);
  const meter = downloadButton.querySelector('.meter');
  meter.hidden = !active.length;
  meter.classList.toggle('unknown', share === null);
  meter.firstElementChild.style.width = share === null ? '' : share + '%';
  const label = 'Downloads' + (active.length ? ' · ' + (share === null ? active.length + ' running' : share + '%') :
    failed ? ' · one failed' : '');
  downloadButton.title = label + ' (' + modKey + 'J)';
  downloadButton.setAttribute('aria-label', label);
}
function renderDownloads() {
  const list = visibleDownloads();
  renderDownloadButton(list);
  const keys = new Set();
  let previous = null;
  const transfers = byId('transfers');
  const focused = downloadPanel.contains(document.activeElement) ? document.activeElement : null;
  for (const {tab, download} of list.slice().reverse()) {
    const key = tab + ':' + download.id;
    keys.add(key);
    const ui = downloadRows.get(key) ?? newDownloadRow(key);
    const {phase, bytes, total} = download;
    const name = downloadName(download);
    ui.name.textContent = name;
    ui.origin.textContent = plain(download.origin).replace(/^https:\/\//, '') || 'Unknown site';
    const words = phaseWords(download);
    if (ui.phase.textContent !== words) ui.phase.textContent = words;
    ui.size.textContent = phase === 'cancelled' || phase === 'failed' || words === 'Preparing' ? '' :
      ' · ' + downloadSize(Number(bytes) || 0) + (phase === 'receiving' && total > 0 ? ' of ' + downloadSize(total) : '');
    ui.progress.hidden = phase !== 'receiving';
    ui.progress.setAttribute('aria-label','Download progress · ' + name);
    if (phase === 'receiving' && total > 0 && bytes <= total) {
      ui.progress.max = total;
      ui.progress.value = bytes;
    } else ui.progress.removeAttribute('value');
    ui.message.textContent = [plain(download.message), phase === 'failed' && !noLink.test(download.message) ? 'Try the link on the page again.' : ''].filter(Boolean).join(' ');
    ui.message.hidden = !ui.message.textContent;
    const done = phase === 'done';
    ui.open.hidden = !done || !download.opens || !!ownerNotice;
    ui.open.setAttribute('aria-label', 'Open in QuireHut · ' + name);
    ui.action.hidden = !running(download) && !done;
    ui.action.textContent = done ? 'Show in folder' : 'Cancel';
    ui.action.setAttribute('aria-label', ui.action.textContent + ' · ' + name);
    ui.dismiss.hidden = running(download);
    ui.dismiss.setAttribute('aria-label','Dismiss · ' + name);
    // A hidden control carries no command.
    if (ui.open.hidden) delete ui.open.dataset.action;
    else ui.open.dataset.action = 'open-download:' + key;
    if (ui.action.hidden) delete ui.action.dataset.action;
    else ui.action.dataset.action = (done ? 'show-download:' : 'cancel-download:') + key;
    if (ui.dismiss.hidden) delete ui.dismiss.dataset.action;
    else ui.dismiss.dataset.action = 'dismiss-download:' + key;
    if ((previous ? previous.nextElementSibling : transfers.firstElementChild) !== ui.row) {
      if (previous) previous.after(ui.row);
      else transfers.prepend(ui.row);
    }
    previous = ui.row;
  }
  for (const [key,ui] of downloadRows) {
    if (keys.has(key)) continue;
    ui.row.remove();
    downloadRows.delete(key);
  }
  byId('noDownloads').hidden = list.length > 0;
  // Keep the keyboard in the panel when the focused control goes away.
  if (focused && (!focused.isConnected || focused.closest('[hidden]'))) {
    (downloadPanel.querySelector('button:not([hidden])') ?? downloadButton).focus({preventScroll:true});
  }
  if (popup === downloadPanel) positionPopup();
  const fresh = list.some(({tab, download}) => !seenDownloads.has(tab + ':' + download.id));
  for (const {tab, download} of list) seenDownloads.add(tab + ':' + download.id);
  // The button draws attention to a new file. An open panel would take the next click from the page.
  downloadButton.classList.toggle('fresh', fresh || (downloadButton.classList.contains('fresh') && list.some(({download}) => running(download))));
}
function toggleDownloads() {
  if (popup === downloadPanel) return closePopup(true);
  openPopup(downloadPanel, downloadButton.hidden ? moreTools : downloadButton);
}
downloadButton.onclick = toggleDownloads;
window.downloadChanged = ({id, downloads, canSuspend}) => {
  const owner = state?.readers?.find(reader => reader.id === id);
  if (!owner?.live || (owner.private && !owner.current)) return;
  owner.downloads = Array.isArray(downloads) ? downloads : [];
  if (canSuspend !== undefined && owner.canSuspend !== canSuspend) {
    owner.canSuspend = canSuspend;
    if (state.resources) renderTabs(state);
  }
  if (sessionEditor.dataset.id === id) syncSession();
  renderDownloads();
};
function renderMemory(next) {
  if (!next.resources) return;
  byId('memory').hidden = typeof next.memory !== 'number';
  byId('memory').textContent = byId('memory').hidden ? '' : 'Browser uses ' + next.memory + ' MiB';
  byId('resourceNotice').hidden = !next.resourceNotice;
  byId('resourceNotice').textContent = next.resourceNotice ?? '';
}
// Native pressure and history events may arrive during an edit or a rewrite.
// Never replay a navigation review or reset input fields on a passive update.
window.updateResources = next => {
  if (!state || next.resources !== state.resources || next.active !== state.active) return;
  // A resource tick cannot move to a different page revision.
  if (state.studioSource && next.studioSource && state.studioSource !== next.studioSource) return;
  const list = ({readers, groups}) => JSON.stringify([readers, groups]);
  const changed = list(next) !== list(state);
  state.readers = next.readers;
  state.groups = next.groups;
  if (changed) {
    renderTabs(state);
    renderDownloads();
    renderProfiles();
  }
  const transferChanged = updateTransfer(next);
  if (transferChanged || (changed && (state.studioSource || state.studioPrevious))) {
    const current = state.readers.find(reader => reader.current);
    const wasHidden = sendStudio.hidden;
    renderArticle(current);
    if (wasHidden !== sendStudio.hidden || (transferChanged && !sendStudio.hidden)) {
      renderNotices(current?.private, false);
      reportChrome();
    }
  }
  renderMemory(next);
};
// The two visible tabs by name, left one first.
function renderSplit() {
  const readers = state.readers ?? [];
  const current = readers.find(reader => reader.current);
  const other = state.split && readers.find(reader => reader.id === state.split);
  const visible = Boolean(other) && state.active === 'Web' && !state.resources && !state.libraryOpen;
  byId('splitBar').hidden = !visible;
  const site = tab => /^https?:/.test(tab?.origin) ? new URL(tab.origin).host : hostOf(tab?.title);
  const names = visible ? [site(current) || 'Current tab', site(other) || 'Other tab'] : [];
  if (state.splitLeft === state.split) names.reverse();
  placeSplitLine(visible);
  const text = visible ? 'Split view: ' + names.join(' and ') : '';
  const status = byId('splitStatus');
  if (status.textContent === text) return;
  status.title = text;
  if (visible) status.replaceChildren('Split view: ', hostName('span', names[0]), ' and ', hostName('span', names[1]));
  else status.replaceChildren();
}
function renderSiteTools(privateTab) {
  const {currentDarkened, currentCanvas, available, currentHost, handoffReason, currentAlwaysExternal} = state.sitePrefs ?? {};
  const contrast = state.theme === 'contrast';
  const button = byId('darkenButton');
  button.disabled = available === false || contrast || Boolean(currentCanvas);
  button.setAttribute('aria-pressed', String(!button.disabled && Boolean(currentDarkened)));
  button.title = available === false ? 'Site preferences are unavailable' : contrast ? 'Darken page is disabled in High Contrast theme' :
    currentCanvas ? 'Darken page is disabled on canvas apps' : 'Darken page for this site';
  const bar = byId('handoffBar');
  bar.hidden = byId('external').hidden || !currentHost || !handoffReason;
  const reason = bar.hidden ? '' : handoffReason;
  if (byId('handoffReason').textContent !== reason) byId('handoffReason').textContent = reason;
  byId('alwaysExternalLabel').hidden = privateTab;
  byId('alwaysExternal').disabled = privateTab || available === false;
  byId('alwaysExternal').checked = Boolean(currentAlwaysExternal);
}
let ownerNotice = '';
const sendStudio = byId('sendStudio');
const sendingStates = ['pending', 'reading'];
function updateTransfer({studioSource, studioPrevious, studioState, studioNotice}) {
  if (studioSource === state.studioSource && studioPrevious === state.studioPrevious && studioState === state.studioState) return false;
  Object.assign(state, {studioSource, studioPrevious, studioState, studioNotice});
  return true;
}
function renderArticle(current) {
  const {studioSource, studioPrevious, studioState} = state;
  const target = studioPrevious ?? studioSource;
  const available = studioState !== 'closed' && !ownerNotice && !state.resources && !state.libraryOpen && !state.siteSelection &&
    current && !current.private && !current.local && current.loaded && state.active === 'Web' && !!target?.startsWith(current.id + ':');
  const pending = sendingStates.includes(studioState);
  const show = studioState === 'opened' || studioState === 'durable';
  // A receipt can free the next page while More is open. Never swap the action under a click.
  if (popup === extraTools && sendStudio.dataset.action && !sendStudio.dataset.action.endsWith(':' + target)) closePopup(true);
  if ((!available || pending) && document.activeElement === sendStudio) closePopup(true);
  sendStudio.hidden = !available;
  sendStudio.disabled = pending;
  sendStudio.querySelector('span').textContent = studioPrevious ?
    (pending ? 'Sending previous page to Studio…' : show ? 'Show previous page in Studio' : 'Retry previous page in Studio') :
    pending ? 'Sending to Markdown Studio…' : show ? 'Show in Markdown Studio' :
    studioState === 'retry' ? 'Retry sending to Markdown Studio' : 'Send to Markdown Studio';
  if (!available || pending) delete sendStudio.dataset.action;
  else sendStudio.dataset.action = (show ? 'show-studio:' : 'send-studio:') + target;
}
window.ownerDisconnected = () => {
  ownerNotice = 'Browser lost contact with QuireHut. Copy unsaved work, paste it into another document and save it before closing Browser.';
  const back = extraTools.querySelector('[data-action="return-to-app"]');
  if (document.activeElement === back) closePopup(true);
  back.hidden = true;
  byId('returnHint').textContent = '';
  if (settings.open) settingsSearch.oninput();
  if (state) renderArticle();
  if (state) renderDownloads();
  window.writingDisconnected?.(ownerNotice);
  if (state) renderNotices(state.readers?.some(reader => reader.current && reader.private), false);
  reportChrome();
};
function renderNotices(privateTab, failed) {
  const previous = state.studioPrevious;
  const sending = previous ? 'Sending the previous page to Markdown Studio…' : 'Sending to Markdown Studio…';
  const article = state.studioState === 'closed' ? 'The Studio document closed. Reload the page to send a new copy.' : !sendStudio.hidden && {
    pending:sending,
    reading:sending,
    retry:previous ? 'Markdown Studio did not confirm the previous page. Choose Retry under More.' : 'Markdown Studio did not confirm the page. Choose Retry under More.',
    opened:previous ? 'The previous page opened in Markdown Studio. Save your document before closing.' : 'Opened in Markdown Studio. Save your document before closing.',
    durable:'Opened in Markdown Studio. A recovery copy is available.'
  }[state.studioState];
  const text = [!privateTab && !ownerNotice && (article || state.studioNotice), !privateTab && state.sessionNotice,
    !privateTab && state.libraryNotice, !privateTab && state.sitePrefs?.notice, state.profileNotice, profileMessage].filter(Boolean).join(' ');
  const message = failed ? 'This page could not open. Close the window and try again.' : state.nav.message;
  byId('message').textContent = [message, text].filter(Boolean).join(' ');
  // A page in front hides <main>. Keep notices above the native page.
  const status = byId('studioStatus');
  status.textContent = [ownerNotice, document.querySelector('main').hidden && text].filter(Boolean).join(' ');
  status.hidden = !status.textContent;
}
let historyRows = 100;
function listAddresses() {
  const needle = byId('filter').value.trim().toLowerCase();
  byId('olderHistory').hidden = true;
  for (const [kind, name] of [['bookmark','bookmarks'], ['history','history']]) {
    const list = byId(name);
    list.replaceChildren();
    if (byId('library').hidden) continue;
    let day, count = 0;
    for (const {id, url, visited} of state.library[name]) {
      if (!url.toLowerCase().includes(needle)) continue;
      if (kind === 'history' && visited) {
        if (++count > historyRows) {
          byId('olderHistory').hidden = false;
          break;
        }
        const date = new Date(visited).toLocaleDateString(undefined,{dateStyle:'medium'});
        if (date !== day) list.append(element('h3',date));
        day = date;
      }
      const item = element('div', null, 'row');
      const visit = control('visit-' + kind + ':' + id, 'Open ' + url, 'globe', url, 'label');
      visit.dir = 'ltr';
      item.append(visit);
      if (kind === 'bookmark' && !state.library.readOnly) {
        bookmarkActions(visit,{id,url});
        const edit = control(null,'Edit bookmark ' + url,'pen');
        edit.onclick = () => editShortcut({id,url});
        item.append(edit,control('forget-bookmark:' + id, 'Remove bookmark ' + url, 'cross'));
      } else if (kind === 'history') {
        const site = new URL(url).hostname;
        const remove = control(null, 'Remove ' + site + ' from history', null, 'Remove site');
        remove.onclick = () => reviewHistory('forget-site:' + id, 'Remove all visits to ' + site + ' from this profile’s history?', 'Remove site');
        item.append(remove,control('forget-history:' + id, 'Remove from history ' + url, 'cross'));
      }
      list.append(item);
    }
    if (!list.childElementCount) list.append(element('p', needle ? 'No matching addresses.' :
      kind !== 'bookmark' ? 'No recorded pages.' : state.library.readOnly ? 'No bookmarks to show.' : 'Use the star on a page to save it here.'));
  }
}
byId('filter').oninput = () => {
  historyRows = 100;
  listAddresses();
  if (state) renderSitePrefsList(state.sitePrefs ?? {});
};
byId('olderHistory').onclick = () => {
  const first = historyRows;
  historyRows += 100;
  listAddresses();
  byId('history').querySelectorAll('.row .label')[first]?.focus();
};
function reviewHistory(action, question, label) {
  byId('clearQuestion').textContent = question;
  byId('confirmClear').dataset.action = action;
  byId('confirmClear').textContent = label;
  byId('clearHour').hidden = byId('clearDay').hidden = action !== 'clear-history' || !state.library.history.length;
  byId('clearReview').hidden = false;
  byId('keepHistory').focus();
}
byId('clear').onclick = () => reviewHistory('clear-history',
  'Choose how much history to remove from this profile. Clearing all also removes recently closed tabs and the saved tab list across profiles. Bookmarks, cookies and sign-ins stay.', 'Clear all history');
byId('record').onclick = () => {
  if (state.library.kept) reviewHistory('history-off',
    'Stop recording and remove this profile’s history? Saved tabs and recently closed tabs stay.', 'Stop and clear history');
};
byId('keepHistory').onclick = () => {
  byId('clearReview').hidden = true;
  byId(byId('clear').hidden ? 'record' : 'clear').focus();
};
function renderLibrary(next, visible, privateTab, web) {
  const library = next.library ?? {};
  const opening = visible && byId('library').hidden;
  byId('library').hidden = !visible;
  byId('libraryButton').hidden = privateTab || !!library.hidden;
  byId('libraryButton').setAttribute('aria-pressed', String(visible));
  byId('bookmark').hidden = privateTab || !web || !!library.readOnly;
  updateBookmark(library.saved);
  byId('clearReview').hidden = true;
  if (!visible) {
    byId('filter').value = '';
    byId('clearQuestion').textContent = '';
    historyRows = 100;
  }
  listAddresses();
  if (!visible) return;
  byId('libraryStatus').textContent = (library.readOnly ? 'Some older bookmarks are hidden for privacy. The list is read-only to protect the original. ' :
    library.available ? 'Bookmarks stay on this device. ' : 'Bookmarks are unavailable. ') +
    (next.session?.available === false ? ' Saving tabs is unavailable.' :
      next.session?.canRestore ? ' Restore or dismiss the previous session before saving new tabs.' :
      next.session?.enabled ? ' Addresses of open tabs are kept for next time. Turn this off in Customize on a new tab.' : '');
  byId('historyStatus').textContent = (library.kept ? (library.historyProblem ? 'Recording paused. ' : 'This profile keeps history on this device. ') :
    library.recording ? 'History ends when you close Browser. Keeping it on this device includes the pages listed here. ' : 'History is off for this profile. ') +
    'Private tabs are never recorded. ' + (library.historyProblem || '');
  byId('record').textContent = library.recording ? 'Stop and clear history' : 'Record history this session';
  if (library.kept) delete byId('record').dataset.action;
  else byId('record').dataset.action = library.recording ? 'history-off' : 'history-on';
  byId('record').hidden = next.live === false && !library.recording;
  byId('keepRecord').hidden = next.live === false || !library.canKeep;
  byId('clear').hidden = !library.history.length && !next.canReopen;
  byId('clear').textContent = library.history.length ? 'Clear history' : 'Clear recently closed tabs';
  if (opening) byId('filter').focus();
}
function renderSitePrefsList(sp) {
  const needle = byId('filter').value.trim().toLowerCase();
  const extHosts = Array.isArray(sp.alwaysExternal) ? sp.alwaysExternal : [];
  byId('externalSitesSection').hidden = !extHosts.length;
  const extBox = byId('externalSites');
  const extButtons = Array.from(extBox.querySelectorAll('button'));
  const focusedExt = extButtons.indexOf(document.activeElement);
  extBox.replaceChildren();
  for (const host of extHosts) {
    if (needle && !host.toLowerCase().includes(needle)) continue;
    const row = document.createElement('div');
    row.className = 'row';
    const label = document.createElement('span');
    label.className = 'details';
    label.dir = 'ltr';
    label.textContent = host;
    const remove = document.createElement('button');
    remove.textContent = 'Remove';
    remove.setAttribute('aria-label', 'Remove ' + host + ' from default browser list');
    remove.onclick = () => send('forget-external:' + host);
    row.append(label, remove);
    extBox.append(row);
  }
  if (focusedExt >= 0 && !extButtons[focusedExt].isConnected && !extBox.contains(document.activeElement)) {
    const remaining = Array.from(extBox.querySelectorAll('button'));
    if (remaining.length) remaining[Math.min(focusedExt, remaining.length - 1)].focus();
    else {
      const heading = byId('library').querySelector('h1');
      heading.tabIndex = -1;
      heading.focus();
    }
  }

  // Unified per-site preferences & permissions list with search filter and focus restoration.
  const sites = Array.isArray(sp.sites)
    ? sp.sites
    : Array.from(new Set([...(sp.alwaysExternal ?? []), ...(sp.darkened ?? [])]))
        .sort()
        .map(host => ({
          host,
          alwaysExternal: (sp.alwaysExternal ?? []).includes(host),
          darkened: (sp.darkened ?? []).includes(host),
        }));
  const prefsBox = byId('sitePrefsList');
  const clearBtn = byId('clearSitePrefs');
  const hadClearFocus = document.activeElement === clearBtn;
  const prevBtns = Array.from(prefsBox.querySelectorAll('button'));
  const focusedPref = prevBtns.indexOf(document.activeElement);
  prefsBox.replaceChildren();
  let matched = 0;
  for (const entry of sites) {
    if (needle && !entry.host.toLowerCase().includes(needle)) continue;
    matched++;
    const item = element('div', null, 'row');
    const info = element('div', null, 'details');
    const hostEl = element('strong', entry.host);
    hostEl.dir = 'ltr';
    const badges = element('div', null, 'badges');
    if (entry.alwaysExternal) badges.append(element('span', 'Always external', 'prefBadge'));
    if (entry.darkened) badges.append(element('span', 'Darken page', 'prefBadge'));
    if (entry.zoom && entry.zoom !== 100) badges.append(element('span', 'Zoom ' + entry.zoom + '%', 'prefBadge'));
    info.append(hostEl, badges);
    const tools = element('div', null, 'tools');
    if (entry.darkened) {
      const unDark = element('button', 'Remove Darken');
      unDark.setAttribute('aria-label', 'Remove Darken page for ' + entry.host);
      unDark.onclick = () => send('forget-darken:' + entry.host);
      tools.append(unDark);
    }
    const reset = element('button', 'Reset');
    reset.setAttribute('aria-label', 'Reset site preferences for ' + entry.host);
    reset.onclick = () => send('reset-site-prefs:' + entry.host);
    tools.append(reset);
    item.append(info, tools);
    prefsBox.append(item);
  }
  if (!matched) {
    prefsBox.append(element('p', sp.available === false ? 'Site preferences are unavailable.' :
      needle ? 'No matching site preferences.' : 'No saved per-site preferences.'));
  }
  clearBtn.hidden = !sites.length;
  if (
    (focusedPref >= 0 && !prevBtns[focusedPref].isConnected && !prefsBox.contains(document.activeElement)) ||
    (hadClearFocus && clearBtn.hidden)
  ) {
    const remaining = Array.from(prefsBox.querySelectorAll('button'));
    if (remaining.length) remaining[Math.min(Math.max(focusedPref, 0), remaining.length - 1)].focus();
    else {
      const heading = byId('library').querySelector('h1');
      heading.tabIndex = -1;
      heading.focus();
    }
  }
}
byId('handoffOpen').onclick = () => {
  if (!byId('handoffBar').hidden) byId('external').click();
};
byId('alwaysExternal').onchange = () => {
  const host = state?.sitePrefs?.currentHost;
  if (!host || byId('handoffBar').hidden || byId('alwaysExternal').disabled) return;
  send((byId('alwaysExternal').checked ? 'always-external-on:' : 'always-external-off:') + host);
};
// Profiles keep their own cookies and sign-ins. Their names are shown only as text.
const profileButton = byId('profileButton');
const profilePanel = byId('profiles');
const profileEditor = byId('profileEditor');
const profileName = byId('profileName');
const eraseDialog = byId('eraseDialog');
const profileColours = {blue:'Blue', green:'Green', orange:'Orange', purple:'Purple', red:'Red', grey:'Grey'};
let profileMessage = '';
let addingProfile = null;
let erasing = null;
for (const [value, name] of Object.entries(profileColours)) {
  const choice = element('input');
  choice.type = 'radio';
  choice.name = 'profileColour';
  choice.value = value;
  choice.dataset.colour = value;
  choice.setAttribute('aria-label', name);
  choice.title = name;
  byId('profileColours').append(choice);
}
function profileList() {
  return Array.isArray(state?.profiles) ? state.profiles.filter(entry => entry && typeof entry.id === 'string') : [];
}
function profileLabel(entry) {
  return plain(entry?.name).trim() || 'Profile';
}
function showAvatar(node, entry) {
  node.dataset.letter = Array.from(profileLabel(entry))[0]?.toLocaleUpperCase() ?? '';
  node.dataset.colour = Object.hasOwn(profileColours, entry?.colour) ? entry.colour : 'grey';
}
function renderProfiles() {
  const profiles = profileList();
  const current = state.readers?.find(reader => reader.current);
  const privateTab = !!current?.private;
  const live = state.live === true;
  const shown = profiles.find(entry => entry.id === (current?.live ? current.profile : null)) ??
    profiles.find(entry => entry.id === state.profile) ?? profiles[0];
  profileButton.hidden = !live;
  profileButton.classList.toggle('private', privateTab);
  showAvatar(profileButton.querySelector('.avatar'), shown);
  const name = privateTab ? 'Private tab' : 'Profile · ' + profileLabel(shown);
  profileButton.title = name;
  profileButton.setAttribute('aria-label', name);
  if (profileButton.hidden && popup === profilePanel) closePopup();
  const who = profilePanel.querySelector('.who');
  who.classList.toggle('private', privateTab);
  showAvatar(who.querySelector('.avatar'), shown);
  who.querySelector('h3').textContent = privateTab ? 'Private tab' : profileLabel(shown);
  who.querySelector('p').textContent = privateTab ? 'Cookies and site data go when you close your private tabs. Files you download stay.' :
    'Sign-ins and site data of this profile stay on this computer until you erase them.';
  // Rebuild only when the list changes, so the keyboard stays where it is.
  const list = byId('profileList');
  const key = JSON.stringify(profiles.map(entry => [entry.id, profileLabel(entry), entry.colour]));
  if (list.dataset.key !== key) {
    const focused = list.contains(document.activeElement) ? document.activeElement.dataset.action : null;
    list.dataset.key = key;
    list.replaceChildren();
    for (const entry of profiles) {
      const label = profileLabel(entry);
      const row = element('div', null, 'profileRow');
      const open = control('new-in-profile:' + entry.id, 'New tab in ' + label, null, label);
      const avatar = element('span', null, 'avatar');
      avatar.setAttribute('aria-hidden', 'true');
      showAvatar(avatar, entry);
      open.prepend(avatar);
      open.querySelector('span:last-child').dir = 'auto';
      const erase = control(null, 'Erase site data of ' + label + '…', 'trash', null, 'icon');
      erase.dataset.profile = entry.id;
      erase.setAttribute('aria-haspopup', 'dialog');
      erase.onclick = () => askErase(entry.id);
      row.append(open, erase);
      list.append(row);
    }
    if (focused) list.querySelector('[data-action="' + focused + '"]')?.focus({preventScroll:true});
  }
  for (const node of list.querySelectorAll('[data-action]')) {
    node.setAttribute('aria-current', String(!privateTab && node.dataset.action === 'new-in-profile:' + shown?.id));
  }
  byId('profileNotice').textContent = profileEditor.open ? '' : [state.profileNotice, profileMessage].filter(Boolean).join(' ');
  if (addingProfile && profileEditor.open) {
    if (profiles.length > addingProfile.count) {
      // The new profile opened a tab, which waits for an address.
      profileEditor.onclose = () => {
        addingProfile = null;
        focusAddress();
      };
      profileEditor.close();
    }
    else if (state.profileNotice) {
      byId('profileError').textContent = plain(state.profileNotice);
      byId('saveProfile').disabled = false;
      addingProfile = null;
      profileName.focus();
    }
  }
  if (erasing && !profiles.some(entry => entry.id === erasing.id) && eraseDialog.open) eraseDialog.close();
}
profileButton.onclick = () => popup === profilePanel ? closePopup(true) : openPopup(profilePanel, profileButton);
function addProfile() {
  profileName.value = '';
  byId('profileError').textContent = '';
  byId('saveProfile').disabled = false;
  const used = new Set(profileList().map(entry => entry.colour));
  const free = Object.keys(profileColours).find(colour => !used.has(colour)) ?? 'blue';
  for (const choice of byId('profileColours').querySelectorAll('input')) choice.checked = choice.value === free;
  showOverlay(profileEditor);
  profileEditor.onclose = () => {
    addingProfile = null;
    (profileButton.hidden ? moreTools : profileButton).focus();
  };
  profileName.focus();
}
byId('addProfile').onclick = addProfile;
byId('cancelProfile').onclick = () => profileEditor.close();
profileName.oninput = () => byId('profileError').textContent = '';
profileName.onkeydown = event => {
  if (event.key !== 'Enter' || event.isComposing || event.keyCode === 229) return;
  event.preventDefault();
  if (!event.repeat) byId('saveProfile').click();
};
byId('saveProfile').onclick = () => {
  const name = profileName.value.trim();
  const length = Array.from(name).length;
  if (!length || length > 32 || name !== plain(name)) {
    byId('profileError').textContent = 'Use 1 to 32 characters without hidden controls.';
    profileName.focus();
    return;
  }
  const colour = byId('profileColours').querySelector('input:checked')?.value ?? 'blue';
  // The program answers with a snapshot that has the profile, or with a notice.
  addingProfile = {count:profileList().length};
  byId('saveProfile').disabled = true;
  send('add-profile:' + JSON.stringify({name, colour}));
};
function eraseRange() {
  const timed = !erasing.site && (mac || byId('eraseKind').value === 'cache');
  byId('eraseRange').hidden = !timed;
  if (!timed) byId('eraseTime').value = 'always';
  const warning = mac ? '' : ' This can also sign you out of other sites in this profile.';
  byId('eraseSite').textContent = erasing.site ? 'All cookies, cache and storage for ' + erasing.site + ', including its subdomains, for all time.' + warning :
    timed ? 'All websites in this profile.' : 'All time for all websites in this profile.';
}
byId('eraseKind').onchange = eraseRange;
window.siteFound = ({id, name, site}) => {
  if (!erasing || erasing.id !== id || erasing.site !== name || !eraseDialog.open) return;
  if (!site) {
    byId('eraseSite').textContent = 'No matching site data found for ' + name + '.';
    return;
  }
  erasing.site = site;
  eraseRange();
  byId('eraseData').disabled = false;
};
function askErase(id, site = null) {
  const entry = profileList().find(item => item.id === id);
  if (!entry) return;
  erasing = {id, name:profileLabel(entry), site};
  byId('eraseTitle').textContent = 'Erase site data of ' + erasing.name + '?';
  byId('eraseKind').value = 'all';
  byId('eraseKind').parentElement.hidden = !!site;
  byId('eraseTime').value = 'hour';
  byId('eraseData').disabled = !!site;
  eraseRange();
  showOverlay(eraseDialog);
  if (site) {
    byId('eraseSite').textContent = 'Looking for data from ' + site + '…';
    send('site-data:' + id);
  }
  eraseDialog.onclose = () => {
    erasing = null;
    (profileButton.hidden ? moreTools : profileButton).focus();
  };
  byId('keepData').focus();
}
byId('keepData').onclick = () => eraseDialog.close();
byId('eraseData').onclick = () => {
  if (!erasing) return;
  const {id, site} = erasing;
  const scope = [id, byId('eraseKind').value, byId('eraseTime').value, site ?? '*'];
  eraseDialog.close();
  profileMessage = 'Erasing site data. Wait for this to finish before closing Browser.';
  renderNotices(state.readers?.some(reader => reader.current && reader.private), false);
  send('erase-profile:' + scope.join(':'));
};
window.eraseResult = ({id, worked, busy, studio}) => {
  const entry = profileList().find(item => item.id === id);
  const name = entry ? profileLabel(entry) : 'this profile';
  profileMessage = worked ? 'Removed the selected data from ' + name + '.' :
    studio ? 'A page in ' + name + ' is waiting for Markdown Studio. Check or save the text before erasing site data.' :
    busy ? 'A download in ' + name + ' is still running. Stop it or let it finish, then erase the site data.' :
    'Not everything in ' + name + ' could be erased. Try again.';
  renderProfiles();
  renderNotices(state.readers?.some(reader => reader.current && reader.private), false);
  reportChrome();
};
