const address = byId('address');
const startSearch = byId('startSearch');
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
  revealBars();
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
function hostName(tag, host) {
  const node = element(tag, null, 'host');
  const name = element('bdi', host);
  name.dir = 'ltr';
  node.append(name);
  return node;
}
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
    domain.append(hostName('strong', site.host), element('span', site.pathname === '/' ? '' : site.pathname));
  } else domain.append(element('span', url));
  renderSite(web ? new URL(url) : null);
}
// What is known about the site in front: its connection, what it may use, and its data.
function renderSite(site) {
  const facts = byId('siteFacts');
  const held = facts.contains(document.activeElement) && document.activeElement.type;
  facts.replaceChildren();
  if (!site) return facts.append(element('p', 'No website is open.'));
  const tab = state?.readers?.find(reader => reader.current);
  const name = element('h3', site.origin);
  name.dir = 'ltr';
  facts.append(name, element('p', site.protocol === 'http:' ? 'Unencrypted connection. Others on the network may see or change what you send.' : 'HTTPS connection. What you send is encrypted on the way to this site.'),
    element('p', byId('permissionsPosture').textContent));
  const awake = awakeSite(tab);
  if (awake) {
    const label = element('label', 'Keep this site awake', 'choice');
    const box = element('input');
    box.type = 'checkbox';
    box.checked = state.awake.sites.includes(awake);
    box.onchange = () => send((box.checked ? 'awake-on:' : 'awake-off:') + awake);
    label.append(box);
    facts.append(label);
  }
  if (tab?.live && !tab.private && state.profile && site.hostname) {
    const remove = control(null, 'Remove this site’s data…', 'trash', 'Remove this site’s data…', 'erases');
    const profile = state.profile;
    remove.onclick = () => askErase(profile, site.hostname);
    facts.append(element('hr'), remove);
  }
  if (held) facts.querySelector(held === 'checkbox' ? 'input' : 'button')?.focus({preventScroll:true});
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
// The choices under a field. The field keeps the keyboard, and one choice is marked.
function choices(list, id) {
  let options = [], at = 0;
  function mark(next) {
    const last = options[at].node;
    last.removeAttribute('id');
    last.setAttribute('aria-selected', 'false');
    at = next;
    const {node} = options[at];
    node.id = id;
    node.setAttribute('aria-selected', 'true');
    node.scrollIntoView?.({block:'nearest'});
  }
  return {
    isOpen: () => options.length > 0,
    chosen: () => options[at]?.entry,
    entryOf: node => options.find(option => option.node === node)?.entry,
    step: by => options.length && mark((at + by + options.length) % options.length),
    clear() {
      options = [];
      const none = element('button');
      none.id = id;
      none.hidden = true;
      list.replaceChildren(none);
    },
    show(sections) {
      list.replaceChildren();
      options = [];
      at = 0;
      for (const {name, entries} of sections) {
        const heading = element('small', name);
        heading.setAttribute('role', 'presentation');
        list.append(heading);
        for (const entry of entries) {
          const node = control(null, '', entry.icon, entry.text);
          node.setAttribute('role', 'option');
          node.removeAttribute('aria-label');
          node.title = entry.title ?? entry.text;
          node.tabIndex = -1;
          node.querySelector('span').dir = entry.url ? 'ltr' : 'auto';
          if (entry.note) node.append(element('small', entry.note));
          node.setAttribute('aria-selected', 'false');
          list.append(node);
          options.push({node, entry});
        }
      }
      if (options.length) mark(0);
    }
  };
}
const suggestions = choices(matches, 'complete');
// The one search behind the address field and the command bar. It reads only what this window already has.
// The address field completes an address from its start. The command bar finds words anywhere.
function search(text, everything) {
  const query = text.toLowerCase();
  const words = query.split(/\s+/).filter(Boolean);
  const library = state.library ?? {};
  const readers = state.readers ?? [];
  const privateTab = readers.some(tab => tab.current && tab.private);
  const bare = url => url.toLowerCase().replace(/^https?:\/\/(www\.)?/, '');
  const seen = new Set();
  const sections = [];
  // Lower is better, and below zero does not belong in the list.
  function place(entry) {
    const find = entry.url ? bare(entry.url) : entry.find.toLowerCase();
    if (!everything && entry.url) {
      const url = entry.url.toLowerCase();
      return url !== query && [url, url.replace(/^https?:\/\//, ''), find].some(start => start.startsWith(query)) ? 0 : -1;
    }
    if (!words.every(word => find.includes(word))) return -1;
    // "Split with" and "Put to sleep" stand there for every tab, so they wait for their own word.
    if (entry.verb && !(words[0]?.length > 1 && entry.verb.startsWith(words[0]))) return -1;
    return !words.length || find.startsWith(words[0]) ? 0 : find.includes(' ' + words[0]) ? 1 : 2;
  }
  function add(name, limit, entries) {
    const found = [];
    for (const entry of entries) {
      const rank = place(entry);
      if (rank < 0 || (entry.url && seen.has(entry.url))) continue;
      if (entry.url) seen.add(entry.url);
      found.push({...entry, rank});
      if (!everything && found.length === limit) break;
    }
    found.sort((a, b) => a.rank - b.rank);
    if (found.length) sections.push({name, entries:found.slice(0, limit), rank:found[0].rank});
  }
  const addresses = (kind, icon, entries = []) => entries.map(({id, url}) =>
    ({url, icon, text:everything ? url.replace(/^https:\/\//, '').replace(/\/$/, '') : url, title:url, run:() => send('visit-' + kind + ':' + id)}));
  // Private tabs and tabs of another profile stay out.
  const here = tab => !privateTab && inSearchProfile(tab);
  const visible = readers.filter(tab => here(tab) && !tab.current && !tab.blank && (everything || !tab.local));
  const tabs = visible.map(tab => {
    const title = tabText(tab);
    const site = plain(tab.origin || tab.title).replace(/^https:\/\//, '');
    const group = groupOf(tab);
    const sleeps = sleepWords(tab);
    return {text:title, find:[title, site, group && groupLabel(group), sleeps].join(' '), icon:tab.pinned ? 'pin' : 'globe',
      note:[site === title ? '' : site, sleeps].filter(Boolean).join(' · '), run:() => send('select-tab:' + tab.id)};
  });
  const history = addresses('history', 'restore', library.recording ? library.history : []);
  if (everything) {
    add('Open tabs', 6, tabs);
    const groups = (state.groups ?? []).filter(group => readers.some(tab => tab.group === group.id && here(tab)));
    add('Groups', 4, groups.map(group => ({text:groupLabel(group), find:groupLabel(group) + ' group', icon:'group',
      note:plain(group.name).trim() && tabCount(membersOf(group).length), run:() => openGroup(group)})));
    add('Commands', words.length ? 7 : 9, commands(visible));
    add('Kept groups', 4, (state.keptGroups ?? []).map(group => ({text:groupLabel(group), find:[groupLabel(group), 'group', ...group.sites ?? []].join(' '),
      icon:'group', note:plain(group.name).trim() && tabCount(group.count), run:
() => send('group-open:' + group.id)})));
  }
  if (!everything || words.length) {
    add('Bookmarks', 5, addresses('bookmark', 'star', library.bookmarks));
    add('History', 5, history);
  }
  if (everything) {
    add('Closed tabs', 6, (state.closed ?? []).map(({n, label}) => ({text:plain(label), find:plain(label) + ' closed', icon:'restore', run:() => send('reopen-closed:' + n)})));
    if (words.length) sections.sort((a, b) => a.rank - b.rank);
  } else add('Switch to tab', 5, tabs);
  return sections;
}
function suggest(value, step = 0) {
  const field = document.activeElement === startSearch ? startSearch : address;
  if (step && popup === matches) return suggestions.step(step);
  if (popup === matches) closePopup();
  if (value.length < 2 || /\s/.test(value) || !state?.library || state.readers?.some(reader => (reader.private || reader.local) && reader.current)) return;
  const found = search(value, false);
  if (!found.length) return;
  suggestions.show(found);
  openPopup(matches, field);
  field.setAttribute('aria-activedescendant', 'complete');
}
function acceptSuggestion(field, entry = suggestions.chosen()) {
  if (!entry || popup !== matches) return;
  closePopup();
  if (!entry.url) return entry.run();
  field.value = entry.url;
  field.dispatchEvent(new Event('input'));
  field.focus();
  field.setSelectionRange(field.value.length,field.value.length);
}
// The command bar lies over the page like a menu and finds everything in one field.
const commandBar = byId('commandBar');
const commandField = byId('commandField');
const commandList = byId('commandList');
const results = choices(commandList, 'chosen');
let barOpener = null;
function findCommands() {
  results.show(search(commandField.value.trim(), true));
  const found = results.isOpen();
  byId('commandStatus').textContent = found ? '' : 'Nothing found on this computer.';
  if (found) commandField.setAttribute('aria-activedescendant', 'chosen');
  else commandField.removeAttribute('aria-activedescendant');
  positionPopup();
}
function toggleCommandBar() {
  if (popup === commandBar) return leaveCommandBar();
  barOpener = document.activeElement;
  commandField.value = '';
  openPopup(commandBar, commandField);
  findCommands();
}
// The keyboard goes back to the page, or to where it was when no page is in front.
function leaveCommandBar() {
  closePopup();
  if (document.querySelector('main').hidden) toPage();
  else barOpener?.focus({preventScroll:true});
}
function runCommand(entry) {
  if (!entry) return;
  closePopup();
  commandField.blur();
  entry.run();
  // A new group asks for its name next.
  if (!popup && !overlayDialogs.size && document.querySelector('main').hidden && document.activeElement === document.body && performance.now() >= nameUntil) toPage();
}
commandField.oninput = event => !event.isComposing && findCommands();
commandField.oncompositionend = () => findCommands();
commandField.onkeydown = event => {
  // WebKit can end composition before the Enter that chose the word.
  if (event.isComposing || event.keyCode === 229) return;
  // In the words, not in the list as in a menu.
  if (event.key === 'Home' || event.key === 'End') return event.stopPropagation();
  if (event.key === 'Enter') !event.repeat && runCommand(results.chosen());
  else if (event.key === 'Escape') leaveCommandBar();
  else if (event.key === 'ArrowDown' || event.key === 'ArrowUp') results.step(event.key === 'ArrowUp' ? -1 : 1);
  else return;
  event.preventDefault();
};
commandList.onmousedown = event => event.preventDefault();
commandList.onclick = event => runCommand(results.entryOf(event.target.closest('button')));
matches.onmousedown = event => event.preventDefault();
matches.onclick = event => {
  const item = event.target.closest('button');
  if (item) acceptSuggestion(popupAnchor, suggestions.entryOf(item));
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
