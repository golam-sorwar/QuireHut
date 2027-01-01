const address = byId('address');
const startSearch = byId('startSearch');
let complete = byId('complete');
const engine = byId('engine');
function showEngine() {
  engine.title = 'Search engine · ' + engine.selectedOptions[0].textContent;
  startSearch.placeholder = 'Search ' + engine.selectedOptions[0].textContent + ' or enter an address';
};
engine.onchange = () => {
  showEngine();
  send('engine:' + engine.value);
};
showEngine();
const matches = byId('matches');
function focusAddress(){
  closePopup();
  address.focus();
  address.select();
}
function updateBookmark(saved) {
  byId('bookmark').setAttribute('aria-pressed', String(!!saved));
  byId('bookmark').title = saved ? 'Remove bookmark' : 'Bookmark page';
  byId('bookmark').setAttribute('aria-label',byId('bookmark').title);
}
// The native page occupies everything below the toolbar. Keep navigation
// help in the trusted tab row, with the current address still visible.
const issue = byId('loadIssue');
const issueBar = byId('issueBar');
const issueReason = byId('issueReason');
let issueShown;
function reportPageError(nav) {
  const message = nav && !nav.loading ? nav.message || '' : '';
  const shown = message && [message, nav.failed, nav.current].join('\n');
  const same = shown === issueShown;
  if (!message || !same) closeIssue();
  issueShown = shown;
  issue.hidden = !message;
  const label = message ? nav.blocked ? 'Blocked' : 'Load failed' : '';
  issue.querySelector('span').textContent = label;
  issue.setAttribute('aria-label', label ? label + ' · Show details' : '');
  if (same) return;
  const site = message && nav.failed ? nav.failed + ' didn’t open' : '';
  byId('issueSite').textContent = site;
  issueReason.textContent = message;
  byId('issueStatus').textContent = site ? site + '. ' + message : message;
  // An older page can still be in view, and its site is not the one to open elsewhere. An empty pop-up has no site.
  byId('issueReview').hidden = !/^https?:/.test(nav?.current ?? '') || (!!site && !!nav.older && hostOf(nav.current) !== nav.failed);
  // A page that did not open explains itself. A blocked link waits for a click.
  if (message && nav.failed != null) openIssue();
}
function openIssue() {
  issueBar.hidden = false;
  issue.setAttribute('aria-expanded','true');
}
function closeIssue(restore = false) {
  if (issueBar.hidden) return;
  issueBar.hidden = true;
  issue.setAttribute('aria-expanded','false');
  if (!restore) return;
  reportChrome();
  issue.focus();
}
issue.onclick = () => {
  if (issue.hidden) return;
  if (!issueBar.hidden) return closeIssue(true);
  openIssue();
  reportChrome();
  issueReason.focus();
};
byId('issueClose').onclick = () => closeIssue(true);
byId('issueReview').onclick = () => {
  if (issueBar.hidden || issue.hidden || byId('external').hidden) return;
  closeIssue();
  byId('external').click();
};
// One symbol left of the address: secure, not secure, or search while there is no
// address. A load problem takes its place. Only a website has a connection to speak of.
function showProtocol(url) {
  const web = /^https?:/.test(url ?? '');
  const http = url?.startsWith('http:') ?? false;
  const info = byId('siteInfo');
  info.classList.toggle('unsafe', http);
  info.querySelector('use').setAttribute('href', http ? '#warning' : '#lock');
  info.title = 'Site information · ' + (http ? 'Not secure' : 'Secure connection');
  info.setAttribute('aria-label', info.title);
  byId('addressIcon').toggleAttribute('hidden', web || !issue.hidden);
  info.hidden = !web || !issue.hidden;
  const domain = byId('domain');
  domain.replaceChildren();
  address.classList.toggle('committed', !!url);
  if (web) {
    const site = new URL(url);
    domain.append(element('strong', site.host), document.createTextNode(site.pathname === '/' ? '' : site.pathname));
    byId('sitePopup').replaceChildren(element('h2',site.origin), element('p',http ? 'Unencrypted connection.' : 'HTTPS connection.'),
      element('p',byId('permissionsPosture').textContent));
    const tab = state?.readers?.find(reader => reader.current);
    if (tab?.live && !tab.private && state.profile && site.hostname) {
      const remove = control(null, 'Remove this site’s data…', 'trash', 'Remove this site’s data…');
      const profile = state.profile;
      remove.onclick = () => askErase(profile, site.hostname);
      byId('sitePopup').append(remove);
    }
  } else {
    domain.append(url ?? '');
    byId('sitePopup').replaceChildren();
  }
}
byId('siteInfo').onclick = () => popup === byId('sitePopup') ? closePopup() : openPopup(byId('sitePopup'),byId('siteInfo'));
// Edited words show the search symbol until they are opened or Escape brings the address back.
function markEditing() {
  byId('omnibox').classList.toggle('editing', document.activeElement === address && address.value !== address.title);
}
// Reload turns into Stop, and a thin line under the address shows the page loading.
function showLoading(loading) {
  byId('reload').hidden = loading;
  byId('stop').hidden = !loading;
  byId('omnibox').classList.toggle('loading', loading);
}
function suggest(value, step = 0) {
  if (step && popup === matches) {
    const options = Array.from(matches.querySelectorAll('button'));
    const active = options[(options.indexOf(complete) + step + options.length) % options.length];
    if (active !== complete) {
      complete.removeAttribute('id');
      complete.setAttribute('aria-selected','false');
      complete = active;
      complete.id = 'complete';
      complete.setAttribute('aria-selected','true');
      complete.scrollIntoView?.({block:'nearest'});
    }
    return;
  }
  if (popup === matches) closePopup();
  const query = value.toLowerCase();
  if (query.length < 2 || /\s/.test(query) || !state?.library || state.readers?.some(reader => (reader.private || reader.local) && reader.current)) return;
  const match = ({url}) => url !== value && (url.toLowerCase().startsWith(query) || url.replace(/^https?:\/\//,'').toLowerCase().startsWith(query));
  const library = state.library;
  const history = library.recording ? library.history : [];
  const tabs = (state.readers ?? []).filter(t => !t.current && !t.local && !t.private && !t.blank && t.title?.toLowerCase().includes(query));
  const seen = new Set();
  const field = document.activeElement === startSearch ? startSearch : address;
  for (const [group,entries] of [['Bookmarks',library.bookmarks],['History',history],['Switch to tab',tabs]]) {
    let count = 0;
    for (const entry of entries) {
      const tab = entries === tabs;
      const text = tab ? entry.title : entry.url;
      if (!tab && (!match(entry) || seen.has(text))) continue;
      if (!count) matches.append(element('small',group));
      const item = seen.size ? element('button') : complete;
      item.hidden = false;
      item.dataset.tab = tab ? entry.id : '';
      item.tabIndex = -1;
      item.setAttribute('role','option');
      item.setAttribute('aria-selected',String(item === complete));
      item.replaceChildren(element('span',text));
      matches.append(item);
      seen.add(text);
      if (++count === 5) break;
    }
  }
  if (seen.size) {
    openPopup(matches,field);
    field.setAttribute('aria-activedescendant','complete');
  }
}
function acceptSuggestion(field, item = complete) {
  if (item.hidden || popup !== matches) return;
  const tab = item.dataset.tab;
  const value = item.textContent;
  closePopup();
  if (tab) return send('select-tab:' + tab);
  field.value = value;
  field.dispatchEvent(new Event('input'));
  field.focus();
  field.setSelectionRange(field.value.length,field.value.length);
}
matches.onmousedown = event => event.preventDefault();
matches.onclick = event => {
  const item = event.target.closest('button');
  if (item) acceptSuggestion(popupAnchor,item);
};
byId('erase').onmousedown = event => event.preventDefault();
byId('erase').onclick = () => {
  address.value = '';
  address.focus();
  address.dispatchEvent(new Event('input'));
};
address.onfocus = () => { byId('erase').hidden = !address.value; };
// The first click selects the whole address, as in other browsers.
address.onmousedown = event => {
  if (document.activeElement === address || event.button !== 0) return;
  event.preventDefault();
  focusAddress();
};
// Typing can overlap an in-page navigation. Restore the committed origin
// when leaving the address field, without interrupting an active edit.
address.onblur = event => {
  byId('erase').hidden = event.relatedTarget !== byId('erase');
  if (state?.active === 'Web' && !state.resources && !state.libraryOpen) {
    address.value = state.nav.current || '';
  }
  markEditing();
  if (popup === matches && !matches.contains(event.relatedTarget)) closePopup();
};
for (const field of [address,startSearch]) {
  field.setAttribute('role','combobox');
  field.setAttribute('aria-controls','matches');
  field.setAttribute('aria-expanded','false');
  field.setAttribute('aria-autocomplete','list');
  field.addEventListener('input', event => {
    byId('erase').hidden = field !== address || !field.value;
    markEditing();
    address.setCustomValidity('');
    startSearch.setCustomValidity('');
    if (!byId('home').hidden) address.value = startSearch.value = field.value;
    suggest(event.isComposing ? '' : field.value);
    if (!byId('review').hidden) {
      // Editing an address cannot approve the destination that was on screen.
      setApproval(false);
      byId('message').textContent = 'Press Enter to review the edited address.';
    }
  });
  field.addEventListener('paste', event => {
    const raw = event.clipboardData?.getData('text/plain');
    if (raw !== undefined && !/[\r\n\u2028\u2029]/.test(raw)) return;
    event.preventDefault();
    if (raw === undefined) return;
    // Join pasted lines: an address broken over lines becomes whole, words get one space.
    const lines = raw.split(/[\r\n\u2028\u2029]+/).map(line => line.trim()).filter(Boolean);
    field.setRangeText(lines.join(/^[a-z][a-z\d+.-]*:\/\//i.test(lines[0] ?? '') ? '' : ' '), field.selectionStart, field.selectionEnd, 'end');
    field.dispatchEvent(new Event('input'));
  });
}
function requestReview(field) {
  if (!field.reportValidity()) return;
  const raw = field.value.trim();
  if (!raw) return field.focus();
  const input = raw.toLowerCase();
  const name = state.examples && (samples.find(name => name.toLowerCase() === input)
    || (input === 'qhfixture://localhost/guide' && 'Guide')
    || (input === 'qhfixture://localhost/app' && (state.active === 'Student' ? 'Student' : 'Admin')));
  if (name) return send(name);
  const command = 'visit:' + byId('engine').value + ':' + raw;
  if (new TextEncoder().encode(command).length > 8192) {
    field.setCustomValidity('This address is too long. Shorten it before trying again.');
    field.reportValidity();
    return;
  }
  // The page gets the keyboard, and the field shows its address as soon as it is known.
  if (state.active === 'Web') field.blur();
  send(command);
}
byId('go').onclick = () => requestReview(startSearch);
