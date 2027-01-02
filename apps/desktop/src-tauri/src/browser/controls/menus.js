const findBar = byId('findBar');
const findText = byId('findText');
let lastFind = '';
function openFind() {
  if (byId('findButton').hidden) return;
  findBar.hidden = false;
  // The compact line makes room first, or the field could not take the keyboard.
  if (state.view?.compact) reportChrome();
  findText.focus();
  findText.select();
}
function closeFind(explicit = false) {
  if (findBar.hidden) return;
  findBar.hidden = true;
  findText.value = lastFind = byId('findCount').textContent = '';
  findText.setCustomValidity('');
  if (explicit) {
    send('find-close');
    moreTools.focus();
  }
}
function findMatch(previous) {
  if (findBar.hidden) return;
  const text = findText.value;
  if (!text.trim()) return findText.focus();
  if (/[\u0000-\u001f\u007f-\u009f\u2028\u2029]/.test(text)) findText.setCustomValidity('Find one line at a time.');
  if (text.length > 1024) findText.setCustomValidity('Find up to 1,024 text units at a time.');
  if (!findText.reportValidity()) return;
  if (text === lastFind) send(previous ? 'find-prev' : 'find-next');
  else {
    lastFind = text;
    send('find:' + text);
  }
}
window.findResult = ({id,count}) => {
  if (findBar.hidden || !lastFind || findText.value !== lastFind ||
      id !== state?.readers?.find(reader => reader.current)?.id || count !== null && !(Number.isSafeInteger(count) && count >= 0)) return;
  byId('findCount').textContent = count === null ? 'Found' : count === 0 ? 'No matches' : count + (count === 1 ? ' match' : ' matches');
};
byId('findButton').onclick = openFind;
byId('findClose').onclick = () => closeFind(true);
byId('findPrev').onclick = () => findMatch(true);
byId('findNext').onclick = () => findMatch(false);
findText.oninput = () => {
  findText.setCustomValidity('');
  byId('findCount').textContent = '';
};
findText.onkeydown = event => {
  if (event.isComposing || event.key !== 'Enter') return;
  event.preventDefault();
  findMatch(event.shiftKey);
};
findText.onpaste = event => {
  const value = event.clipboardData?.getData('text/plain');
  if (value === undefined || /[\r\n\u2028\u2029]/.test(value)) {
    event.preventDefault();
    findText.setCustomValidity('Find one line at a time.');
    findText.reportValidity();
  }
};
const moreTools = byId('moreTools');
const extraTools = byId('extraTools');
for (const kbd of extraTools.querySelectorAll('kbd')) {
  const item = kbd.parentElement;
  const hint = item.dataset.action === 'resources' ? byId('resources').title : item.title || document.querySelector('[data-action="' + item.dataset.action + '"]')?.title;
  kbd.textContent = hint?.match(/\(([^)]+)\)$/)?.[1] ?? '';
}
// Every action of the bar and of More that works right now, by its own button, so that nothing is listed twice.
function commands(others) {
  const list = [];
  const add = (text, run, icon, note = '', verb = '') => list.push({text, find:text + ' ' + (verb ? '' : 'command'), run, icon, note, verb});
  const buttons = [...extraTools.querySelectorAll('button'), ...['back','forward','reload','stop','bookmark'].map(byId)];
  for (const button of buttons) {
    if (button.disabled || button.closest('[hidden]') || button.id === 'commandButton') continue;
    // These shortcuts pick from the whole window. Search lists the specific tabs in this profile instead.
    if (button.id === 'reopen' || (button.id === 'splitButton' && button.getAttribute('aria-pressed') !== 'true')) continue;
    const text = button.getAttribute('aria-label') ?? Array.from(button.childNodes).filter(node => node.nodeName !== 'KBD').map(node => node.textContent).join('').trim();
    // A Studio receipt can change Retry into Send for a different page while the command bar is open.
    const action = button.dataset.action;
    const run = () => { if (button.dataset.action === action) button.click(); };
    add(text, run, button.querySelector('use')?.getAttribute('href').slice(1) ?? (button.closest('#capture') ? 'camera' : 'command'),
      button.querySelector('kbd')?.textContent || button.title.match(/\(([^)]+)\)$/)?.[1]);
  }
  const readers = state.readers ?? [];
  const current = readers.find(reader => reader.current);
  if (state.groups && readers.some(reader => reader.audible && !reader.muted)) add('Mute all tabs', () => send('mute-all'), 'silent');
  if (canStandAside()) add(state.view.side ? 'Tabs at the top' : 'Tabs at the side', () => setView('side', !state.view.side), 'side');
  const site = awakeSite(current);
  if (site) {
    const on = state.awake.sites.includes(site);
    add(on ? 'Let this site sleep' : 'Keep this site awake', () => send((on ? 'awake-off:' : 'awake-on:') + site), 'moon');
  }
  if (current && canGroup(current)) add('New group with this tab', () => newGroup(current.id), 'group');
  for (const reader of others) {
    const name = tabText(reader);
    if (!byId('splitButton').hidden && reader.loaded && state.active === 'Web') add('Split with ' + name, () => send('split-tab:' + reader.id), 'side', '', 'split');
    if (canSleep(reader)) add('Put to sleep: ' + name, () => send('suspend-tab:' + reader.id), 'moon', '', 'put to sleep');
  }
  return list;
}
byId('commandButton').onclick = event => {
  event.stopPropagation();
  toggleCommandBar();
};
byId('compactButton').onclick = () => setView('compact', !state.view.compact);
moreTools.onclick = () => popup === extraTools ? closePopup(true) : openPopup(extraTools, moreTools);
byId('pinWriter').onclick = () => byId('writingButton').click();
const settings = byId('settings');
const settingsSearch = byId('settingsSearch');
// Keyboard focus can land under the sticky search field even after native scrolling.
for (const panel of [allTabs,settings]) panel.addEventListener('focusin', event => {
  if (event.target.closest('.group, #allTabs button')) event.target.scrollIntoView?.({block:'nearest'});
});
settingsSearch.oninput = () => {
  const term = settingsSearch.value.trim().toLowerCase();
  const privateTab = state.readers?.some(tab => tab.current && tab.private);
  let found = false;
  for (const group of settings.querySelectorAll('.group')) {
    group.hidden = (group.id === 'preferences' && privateTab) || !group.textContent.toLowerCase().includes(term);
    if (!group.hidden) found = true;
  }
  byId('noSettings').hidden = found;
};
// Some search fields consume Escape even when there is nothing left to clear.
settingsSearch.onkeydown = event => {
  if (event.key !== 'Escape' || event.isComposing || event.keyCode === 229) return;
  event.preventDefault();
  if (event.repeat) return;
  if (!settingsSearch.value) return settings.close();
  settingsSearch.value = '';
  settingsSearch.oninput();
};
function openSettings(target, opener = moreTools) {
  settingsSearch.value = '';
  settingsSearch.oninput();
  showOverlay(settings);
  settings.onclose = () => (opener.closest('[hidden]') ? moreTools : opener).focus();
  settings.scrollTop = 0;
  target.focus();
}
byId('openSettings').onclick = () => openSettings(settingsSearch);
byId('customize').onclick = event => openSettings(byId('blankStart'), event.currentTarget);
byId('closeSettings').onclick = () => settings.close();
byId('manageLibrary').onclick = () => { settings.close(); if (!state.libraryOpen) send('library'); };
byId('manageMemory').onclick = () => { settings.close(); if (!state.resources) send('resources'); };
byId('browserTheme').onchange = () => send('appearance:' + byId('browserTheme').value);
byId('downloadsItem').onclick = () => {
  closePopup();
  toggleDownloads();
};
