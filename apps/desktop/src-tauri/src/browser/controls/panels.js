const policy = byId('policy');
const budget = byId('budget');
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
function sessionBusy(reader) {
  return ['choosing','receiving','verifying'].includes(reader.download?.phase);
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
  byId('sessionTitle').querySelector('span').textContent = (reader.private ? 'Private' : 'Temporary') + ' session ' + id;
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
byId('saveSession').onclick = () => {
  const reader = editableSession(sessionEditor.dataset.id);
  if (!reader) return;
  const label = sessionName.value.trim();
  if (label.length > 80 || Array.from(label).length > 40 || /[\u0000-\u001f\u007f-\u009f\u061c\u200b\u200e\u200f\u2028-\u202e\u2066-\u206f\ufeff]/.test(sessionName.value)) {
    byId('sessionError').textContent = 'Use up to 40 characters without hidden controls.';
    sessionName.focus();
    return;
  }
  endSessionEdit();
  send('label-tab:' + reader.id + ':' + label);
};
const downloadButton = byId('downloadButton');
const downloadLabels = {choosing:'Save as…', receiving:'Downloading', verifying:'Verifying', done:'Saved', failed:'Failed', cancelled:'Cancelled'};
const downloadRows = new Map();
let displaySize;
function downloadName(download) {
  return download.name.replace(/[\u0000-\u001f\u007f\u202a-\u202e\u2066-\u2069]/g,'') || 'Download';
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
function newDownloadRow(id) {
  const row = element('div',null,'transfer');
  const name = element('strong');
  name.dir = 'auto';
  const origin = element('small');
  origin.dir = 'ltr';
  const phase = element('span');
  phase.setAttribute('role','status');
  const size = element('span');
  const info = element('small');
  info.append(phase,size);
  const progress = element('progress');
  const message = element('p');
  const action = element('button');
  row.append(name,origin,info,progress,message,action);
  byId('transfers').append(row);
  const parts = {row,name,origin,phase,size,progress,message,action};
  downloadRows.set(id,parts);
  return parts;
}
// A transfer stays with its originating tab. Reuse its controls on updates
// so keyboard focus and the user's edits elsewhere in the toolbar survive.
function renderDownloadButton(active) {
  const phase = active ? downloadLabels[active.phase] : '';
  let label = phase;
  if (active?.phase === 'receiving') {
    label = active.total > active.bytes ? Math.floor(active.bytes / active.total * 100) + '%' : downloadSize(active.bytes);
  }
  downloadButton.hidden = !label;
  downloadButton.classList.toggle('failed',active?.phase === 'failed');
  downloadButton.querySelector('span').textContent = label;
  const detail = phase === label ? phase : phase + ' · ' + label;
  downloadButton.title = label ? 'View download in Resources · ' + detail + ' · ' + downloadName(active) : '';
  downloadButton.setAttribute('aria-label',downloadButton.title || 'View download in Resources');
}
function renderDownloads(changed) {
  const current = state.readers?.find(reader => reader.current);
  if (!changed || changed === current) {
    renderDownloadButton(current?.live && !byId('zoom').hidden && !state.siteSelection ? current.download : null);
  }
  if (!state.resources && !downloadRows.size) return;
  const visible = new Set();
  if (state.resources) for (const reader of state.readers ?? []) {
    const {download, id} = reader;
    if (!reader.live || !download || !Object.hasOwn(downloadLabels,download.phase)) continue;
    if ((current?.private || reader.private) && reader !== current) continue;
    visible.add(id);
    if (changed && changed !== reader) continue;
    const ui = downloadRows.get(id) ?? newDownloadRow(id);
    const {phase,bytes,total} = download;
    const pending = sessionBusy(reader);
    const name = downloadName(download);
    const status = downloadLabels[phase];
    ui.name.textContent = name;
    ui.origin.textContent = download.origin;
    if (ui.phase.textContent !== status) ui.phase.textContent = status;
    ui.size.textContent = phase === 'choosing' ? '' : ' · ' + downloadSize(bytes) + (total > 0 ? ' of ' + downloadSize(total) : '');
    ui.progress.hidden = phase !== 'receiving';
    ui.progress.setAttribute('aria-label','Download progress · ' + name);
    if (total > 0 && bytes <= total) {
      ui.progress.max = total;
      ui.progress.value = bytes;
    } else ui.progress.removeAttribute('value');
    ui.message.classList.toggle('failed',phase === 'failed');
    ui.message.textContent = [download.message, phase === 'failed' ? 'Click the original link again to retry.' : ''].filter(Boolean).join(' ');
    ui.message.hidden = !ui.message.textContent;
    ui.action.dataset.action = (pending ? 'cancel-download:' : 'dismiss-download:') + id;
    ui.action.textContent = pending ? 'Cancel' : 'Dismiss';
    ui.action.setAttribute('aria-label',ui.action.textContent + ' download · ' + name);
  }
  for (const [id,ui] of downloadRows) {
    if (visible.has(id)) continue;
    if (document.activeElement === ui.action && state.resources) tabFilter.focus({preventScroll:true});
    ui.row.remove();
    downloadRows.delete(id);
  }
  byId('downloads').hidden = !visible.size;
}
window.downloadChanged = ({id, download}) => {
  const owner = state?.readers?.find(reader => reader.id === id);
  if (!owner?.live || (owner.private && !owner.current)) return;
  owner.download = download;
  if (sessionEditor.dataset.id === id) syncSession();
  if (owner.current || state.resources) renderDownloads(owner);
};
function renderPolicy(next) {
  if (!next.resources) return;
  const mode = next.policy ?? 'balanced';
  policy.value = mode;
  byId('modeName').textContent = policy.selectedOptions[0]?.textContent;
  const help = {
    keep:'Pages stay loaded until you unload or close them.',
    balanced:'Aim for 5 loaded tabs. Eligible pages can unload after 15 minutes of inactivity.',
    save:'Aim for 2 loaded tabs. Eligible pages can unload after 3 minutes of inactivity.'
  };
  byId('policyHelp').textContent = help[mode];
  const idleInput = byId('idleMinutes');
  byId('idleLabel').hidden = byId('idleHelp').hidden = mode === 'keep';
  if (document.activeElement !== idleInput) idleInput.value = String(next.idleMinutes ?? 0);
  byId('budgetLabel').hidden = byId('budgetHelp').hidden = !next.budgetSupported || mode === 'keep';
  if (document.activeElement !== budget) budget.value = String(next.budget ?? 0);
  byId('memory').hidden = !next.budgetSupported;
  byId('memory').textContent = next.memory == null ? 'Memory reading unavailable' :
    'Browser processes · ' + next.memory + ' MiB (PSS)' +
    (mode !== 'keep' && next.budget > 0 && next.memory > next.budget ? ' · above soft budget' : '');
  byId('resourceNotice').hidden = !next.resourceNotice;
  byId('resourceNotice').textContent = next.resourceNotice ?? '';
}
policy.onchange = () => send('policy:' + policy.value);
budget.onchange = () => {
  if (!budget.reportValidity()) return;
  send('budget:' + budget.valueAsNumber);
};
budget.onkeydown = event => {
  if (event.key === 'Enter' && budget.reportValidity()) budget.blur();
};
const idleInput = byId('idleMinutes');
idleInput.onchange = () => {
  if (!idleInput.reportValidity()) return;
  const mins = idleInput.value === '' ? 0 : idleInput.valueAsNumber;
  if (!Number.isInteger(mins) || mins < 0 || mins > 240) return;
  idleInput.value = String(mins);
  send('idle:' + mins);
};
idleInput.onkeydown = event => {
  if (event.key === 'Enter' && idleInput.reportValidity()) idleInput.blur();
};
// Native pressure and history events may arrive during an edit or a rewrite.
// Never replay a navigation review or reset input fields on a passive update.
window.updateResources = next => {
  if (!state || next.resources !== state.resources || next.active !== state.active) return;
  // A resource tick cannot navigate to a different article revision.
  if (state.studioSource && next.studioSource && state.studioSource !== next.studioSource) return;
  const changed = JSON.stringify(next.readers) !== JSON.stringify(state.readers);
  state.readers = next.readers;
  if (changed) {
    renderTabs(state);
    renderDownloads();
  }
  const transferChanged = next.studioSource !== state.studioSource || next.studioState !== state.studioState;
  if (transferChanged || (changed && state.studioSource)) {
    state.studioSource = next.studioSource;
    state.studioState = next.studioState;
    if (transferChanged) state.studioNotice = next.studioNotice;
    const current = state.readers.find(reader => reader.current);
    const wasHidden = sendStudio.hidden;
    renderArticle(current);
    if (wasHidden !== sendStudio.hidden || (transferChanged && (!sendStudio.hidden || (approvalAllowed && !byId('review').hidden)))) {
      renderNotices(current?.private, false);
      reportChrome();
    }
  }
  renderPolicy(next);
};
// The two visible tabs by name, left one first.
function renderSplit() {
  const readers = state.readers ?? [];
  const current = readers.find(reader => reader.current);
  const other = state.split && readers.find(reader => reader.id === state.split);
  const visible = Boolean(other) && state.active === 'Web' && !state.resources && !state.libraryOpen;
  byId('splitBar').hidden = !visible;
  const names = visible ? [current?.title || 'Current tab', other.title || 'Other tab'] : [];
  if (state.splitLeft === state.split) names.reverse();
  const text = visible ? 'Split view: ' + names.join(' and ') : '';
  const status = byId('splitStatus');
  if (status.textContent === text) return;
  status.title = text;
  if (visible) status.replaceChildren('Split view: ', element('span', names[0]), ' and ', element('span', names[1]));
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
let approvalAllowed = false;
function renderArticle(current) {
  const {studioSource, studioState, nav} = state;
  // Native offers an unloaded article only on review of its original URL.
  const review = !state.active && !current?.loaded && studioState && !byId('review').hidden &&
    approvalAllowed && !nav.shortened && !nav.sensitiveSearch && address.value === nav.review;
  const available = studioState !== 'closed' && !ownerNotice && !state.resources && !state.libraryOpen && current &&
    !current.private && !current.live && !current.local && studioSource?.startsWith(current.id + ':') &&
    ((state.active === 'Web' && current.loaded) || review);
  const pending = studioState === 'pending';
  // Waiting pauses Reader Mode. Editing the address withdraws approval altogether.
  byId('read').disabled = !approvalAllowed || byId('read').hidden || pending;
  const show = studioState === 'opened' || studioState === 'durable';
  if ((!available || pending) && document.activeElement === sendStudio) closePopup(true);
  sendStudio.hidden = !available;
  sendStudio.disabled = pending;
  sendStudio.querySelector('span').textContent = pending ? 'Sending to Markdown Studio…' : show ? 'Show in Markdown Studio' :
    studioState === 'retry' ? 'Retry sending to Markdown Studio' : 'Send to Markdown Studio';
  if (!available || pending) delete sendStudio.dataset.action;
  else sendStudio.dataset.action = (show ? 'show-studio:' : 'send-studio:') + studioSource;
}
window.ownerDisconnected = () => {
  ownerNotice = 'Browser lost contact with QuireHut. Copy unsaved work, paste it into another document and save it before closing Browser.';
  const back = extraTools.querySelector('[data-action="return-to-app"]');
  if (document.activeElement === back) closePopup(true);
  back.hidden = true;
  byId('returnHint').textContent = '';
  if (settings.open) settingsSearch.oninput();
  if (state) renderArticle();
  window.writingDisconnected?.(ownerNotice);
  if (state) renderNotices(state.readers?.some(reader => reader.current && reader.private), false);
  reportChrome();
};
function renderNotices(privateTab, failed) {
  const article = state.studioState === 'closed' ? 'The Studio document closed. Reload the article to send a fresh copy.' : !sendStudio.hidden && {
    pending:'Sending to Markdown Studio…',
    retry:'Markdown Studio did not confirm the article. Choose Retry under More.',
    opened:'Opened in Markdown Studio. Save your document before closing.',
    durable:'Opened in Markdown Studio. A recovery copy is available.'
  }[state.studioState];
  const waiting = state.studioState === 'pending' && approvalAllowed && !byId('read').hidden && 'Waiting for Markdown Studio…';
  const text = privateTab ? '' : [!ownerNotice && (article || waiting || state.studioNotice), state.sessionNotice, state.libraryNotice, state.sitePrefs?.notice].filter(Boolean).join(' ');
  const message = failed ? 'This page could not open. Close the window and try again.' : state.nav.message;
  byId('message').textContent = [message, text].filter(Boolean).join(' ');
  // A live or Reader page hides <main>. Keep notices above the native page.
  const status = byId('studioStatus');
  status.textContent = [ownerNotice, document.querySelector('main').hidden && text].filter(Boolean).join(' ');
  status.hidden = !status.textContent;
}
function listAddresses() {
  const needle = byId('filter').value.trim().toLowerCase();
  for (const [kind, name] of [['bookmark','bookmarks'], ['history','history']]) {
    const list = byId(name);
    list.replaceChildren();
    if (byId('library').hidden) continue;
    let day;
    for (const {id, url, visited} of state.library[name]) {
      if (!url.toLowerCase().includes(needle)) continue;
      if (kind === 'history' && visited) {
        const date = new Date(visited).toLocaleDateString(undefined,{dateStyle:'medium'});
        if (date !== day) list.append(element('h3',date));
        day = date;
      }
      const item = element('div', null, 'row');
      const visit = control('visit-' + kind + ':' + id, 'Review ' + url, 'globe', url, 'label');
      visit.dir = 'ltr';
      item.append(visit);
      if (kind === 'bookmark' && !state.library.readOnly) {
        bookmarkActions(visit,{id,url});
        const edit = control(null,'Edit bookmark ' + url,'pen');
        edit.onclick = () => editShortcut({id,url});
        item.append(edit,control('forget-bookmark:' + id, 'Remove bookmark ' + url, 'cross'));
      } else if (kind === 'history') item.append(control('forget-history:' + id, 'Remove from history ' + url, 'cross'));
      list.append(item);
    }
    if (!list.childElementCount) list.append(element('p', needle ? 'No matching addresses.' :
      kind !== 'bookmark' ? 'No recorded pages.' : state.library.readOnly ? 'No bookmarks to show.' : 'Use the star on a page to save it here.'));
  }
}
byId('filter').oninput = () => {
  listAddresses();
  if (state) renderSitePrefsList(state.sitePrefs ?? {});
};
byId('clear').onclick = () => {
  byId('clearReview').hidden = false;
  byId('keepHistory').focus();
};
byId('keepHistory').onclick = () => {
  byId('clearReview').hidden = true;
  byId('clear').focus();
};
function renderLibrary(next, visible, privateTab, web) {
  const library = next.library ?? {};
  const opening = visible && byId('library').hidden;
  byId('library').hidden = !visible;
  byId('libraryButton').hidden = privateTab;
  byId('libraryButton').setAttribute('aria-pressed', String(visible));
  byId('bookmark').hidden = privateTab || !web || !!library.readOnly;
  updateBookmark(library.saved);
  byId('clearReview').hidden = true;
  if (!visible) byId('filter').value = '';
  listAddresses();
  if (!visible) return;
  byId('libraryStatus').textContent = (library.readOnly ? 'Some older bookmarks are hidden for privacy. The list is read-only to protect the original. ' :
    library.available ? 'Bookmarks stay on this device. ' : 'Bookmarks are unavailable. ') +
    (library.recording ? 'Eligible pages stay in memory this session. Stopping or clearing also clears recently closed tabs.' : 'History is off. Recently closed public tabs can still be reopened this session.') +
    (next.session?.available === false ? ' Saving tabs is unavailable.' :
      next.session?.canRestore ? ' Restore or dismiss the previous session before saving new tabs.' :
      next.session?.enabled ? ' Addresses of open tabs are kept for next time. Turn this off in Customize on a new tab.' : '');
  byId('record').textContent = library.recording ? 'Stop and clear history' : 'Record history this session';
  byId('record').dataset.action = library.recording ? 'history-off' : 'history-on';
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
