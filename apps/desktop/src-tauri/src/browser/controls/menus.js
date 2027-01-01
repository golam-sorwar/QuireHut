const findBar = byId('findBar');
const findText = byId('findText');
let lastFind = '';
function openFind() {
  if (byId('findButton').hidden) return;
  closeIssue();
  findBar.hidden = false;
  findBar.parentElement.classList.add('finding');
  findText.focus();
  findText.select();
}
function closeFind(explicit = false) {
  if (findBar.hidden) return;
  findBar.hidden = true;
  findBar.parentElement.classList.remove('finding');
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
byId('reading').onclick = event => openSettings(byId('readerSpacing'), event.currentTarget);
byId('closeSettings').onclick = () => settings.close();
byId('manageLibrary').onclick = () => { settings.close(); if (!state.libraryOpen) send('library'); };
byId('manageMemory').onclick = () => { settings.close(); if (!state.resources) send('resources'); };
for (const [id, key] of [['browserTheme','appearance'],['readerWidth','reader-width'],['readerSpacing','reader-spacing']]) {
  byId(id).onchange = () => send(key + ':' + byId(id).value);
}
