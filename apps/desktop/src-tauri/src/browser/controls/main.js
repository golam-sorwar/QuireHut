function render(next, failed) {
  const previous = state;
  document.documentElement.dataset.theme = ['light','dark','contrast','system'].includes(next.theme) ? next.theme : 'system';
  document.documentElement.dataset.motion = next.motion === 'reduced' ? 'reduced' : 'system';
  const nav = next.nav;
  // A fixture selection temporarily covers its native page during rewrite.
  // Keep the source role current even if the last reader was private.
  if (fixtures(next).includes(next.active) && next.readers?.some(reader => reader.current)) {
    next = {...next, readers:next.readers.map(reader => ({...reader, current:false}))};
  }
  const current = next.readers?.find(reader => reader.current);
  const last = previous?.readers?.find(reader => reader.current);
  const sameTab = current && last && current.id === last.id && current.private === last.private;
  const privateTab = !!current?.private;
  const library = !!next.libraryOpen && !privateTab;
  const panel = next.resources || library;
  const web = next.active === 'Web' && !panel;
  const review = !panel && !next.active && !nav.loading && !!nav.review;
  const articleReview = next.studioSource && next.studioSource === previous?.studioSource && nav.interactive === previous.nav.interactive;
  const sameReview = review && sameTab && (!nav.interactive || articleReview) && !nav.local && !byId('review').hidden &&
    previous.nav.serial === nav.serial && previous.nav.review === nav.review && previous.nav.canHandoff === nav.canHandoff &&
    previous.nav.handoff === nav.handoff && previous.nav.sensitiveSearch === nav.sensitiveSearch;
  const sensitive = review && nav.sensitiveSearch === true;
  const project = !!current?.local;
  const localReview = review && !!nav.local && !privateTab && nav.review.startsWith('http:');
  const live = !!current?.live;
  const interactive = review && !!nav.interactive && !nav.external && !localReview;
  const siteSelection = next.siteSelection === true && !privateTab && !panel;
  const canWrite = !privateTab && !project && !localReview && !live && !siteSelection;
  const home = !panel && !next.active && !review && !nav.loading;
  const sameHome = home && sameTab && !previous.active && !previous.resources && !previous.libraryOpen &&
    !previous.nav.review && !previous.nav.loading;
  const samePage = web && sameTab && previous.active === 'Web' && previous.nav.current === nav.current &&
    !previous.resources && !previous.libraryOpen;
  if (!samePage && !sameHome && !sameReview) closePopup();
  state = next;
  forgetQuestions(({tab}) => !web || (tab !== current?.id && tab !== next.split));
  document.querySelector('main').hidden = !!next.active && !panel;
  byId('home').hidden = !home || privateTab || !!next.blankStart;
  if (sameHome && previous.blankStart && !byId('home').hidden) startSearch.value = address.value;
  const profile = byId('profile');
  const mode = privateTab ? 'Private' : project ? 'Local' : live ? 'Session ' + current.id : 'Reader';
  profile.classList.toggle('private',privateTab);
  profile.querySelector('use').setAttribute('href',privateTab ? '#lock' : project ? '#shield' : live ? '#globe' : '#book');
  profile.querySelector('span').textContent = mode;
  profile.querySelector('p').textContent = privateTab ? 'This tab keeps no history or bookmarks. Downloads and other browsers can leave records.' :
    project ? 'Temporary local project. This tab has its own site data.' : live ? 'Temporary session. Cookies and site data end when you close this tab.' :
    'Reader Mode loads text without scripts or cookies. Review each destination before opening it.';
  byId('reading').hidden = !web || live || project;
  byId('pinWriter').hidden = !canWrite || !next.writing || !next.pinWriting;
  byId('privateHome').hidden = !home || !privateTab;
  byId('review').hidden = !review;
  byId('loading').hidden = !nav.loading || panel || web;
  const openingDownloads = document.activeElement === downloadButton;
  const openedPanel = next.resources && byId('panel').hidden;
  byId('panel').hidden = !next.resources;
  if (!sameTab) closeIssue();
  reportPageError(web && live && !project && !siteSelection ? nav : null);
  byId('writingButton').hidden = !canWrite;
  byId('reopen').hidden = !next.canReopen || privateTab;
  byId('zoom').hidden = !web;
  byId('findButton').hidden = !web || !(live || project) || siteSelection;
  if (!sameTab || byId('findButton').hidden) closeFind();
  byId('zoomIn').disabled = next.zoom >= 300;
  byId('zoomOut').disabled = next.zoom <= 50;
  byId('scale').textContent = (next.zoom ?? 100) + '%';
  byId('scale').setAttribute('aria-label', 'Reset zoom, currently ' + byId('scale').textContent);
  byId('back').disabled = !web || project || !nav.back;
  byId('forward').disabled = !web || project || !nav.forward;
  const external = byId('external');
  external.hidden = !web || project || !current;
  if (external.hidden) delete external.dataset.action;
  else external.dataset.action = 'external:' + current.id;
  const another = byId('another');
  another.hidden = !web || !(project || live) || siteSelection;
  if (another.hidden) delete another.dataset.action;
  else another.dataset.action = 'duplicate-tab:' + current.id;
  another.title = 'Open another session' + (another.hidden ? '' : ' · ' + (current.label || 'Session ' + current.id));
  another.setAttribute('aria-label',another.title);
  showProtocol(web ? project ? current.origin : nav.current : '');
  showLoading(!!nav.loading);
  byId('reload').disabled = !next.active || panel || project;
  if (next.studioNotice && !ownerNotice) {
    const dn = byId('draftNotice');
    if (dn) dn.textContent = next.studioNotice;
  }
  // Session Restore banner (visible on Home and Library for non-private tabs).
  const sessionInfo = next.session ?? {};
  const restoreEl = byId('sessionRestore');
  const hadRestoreFocus = restoreEl.contains(document.activeElement);
  const showRestore = !privateTab && Boolean(sessionInfo.canRestore) && (home || library);
  restoreEl.hidden = !showRestore;
  byId('dismissSessionBtn').disabled = sessionInfo.available === false;
  if (hadRestoreFocus && !showRestore) {
    if (library) byId('filter').focus({preventScroll:true});
    else if (home) startSearch.focus({preventScroll:true});
  }
  if (showRestore) {
    const n = Number(sessionInfo.tabCount) || 0;
    byId('sessionRestoreText').textContent = (n === 1 ? '1 tab' : n + ' tabs') +
      ' available to restore. Review each address before reloading.' +
      (sessionInfo.available === false ? ' The saved list cannot be changed.' : '');
  } else byId('sessionRestoreText').textContent = '';
  // Split View controls & live status announcement.
  const splitTarget = next.split ? (next.readers ?? []).find(r => r.id === next.split) : null;
  const samePrivacyCount = (next.readers ?? []).filter(r => r.private === privateTab).length;
  const splitBtn = byId('splitButton');
  splitBtn.hidden = panel || library || samePrivacyCount < 2;
  splitBtn.setAttribute('aria-pressed', String(Boolean(splitTarget)));
  splitBtn.title = (splitTarget ? 'Close split view' : 'Split view') + ' (' + shiftMod + 'S)';
  splitBtn.setAttribute('aria-label', splitTarget ? 'Close split view' : 'Split view');
  splitBtn.querySelector('span').textContent = splitBtn.getAttribute('aria-label');
  renderSplit();
  byId('darkenButton').hidden = !web || panel || privateTab;
  renderSiteTools(privateTab);
  renderSitePrefsList(next.sitePrefs ?? {});
  byId('destination').textContent = review ? nav.review : '';
  byId('warning').hidden = !review || !nav.review.startsWith('http:');
  byId('question').setAttribute('aria-describedby', byId('warning').hidden ? 'destination reviewSummary' : 'destination warning reviewSummary');
  byId('mode').hidden = nav.external || localReview;
  byId('browse').hidden = byId('browseMode').hidden = !interactive;
  const newTab = review && !nav.external && nav.newTab === true;
  byId('linkNote').hidden = !newTab;
  const reuse = interactive && !newTab && nav.reuse === true;
  byId('fresh').hidden = byId('reuseNote').hidden = !reuse;
  byId('browse').querySelector('span').textContent = reuse ? 'Browse in this tab' : newTab ? 'Browse in new tab' : 'Browse';
  byId('read').classList.toggle('primary',!interactive);
  byId('localMode').hidden = !localReview;
  byId('webDisclosure').hidden = localReview || newTab || nav.handoff;
  byId('signInHelp').hidden = newTab || !nav.canHandoff || nav.handoff;
  byId('outsideOnly').hidden = !nav.handoff;
  const outside = byId('outside');
  outside.hidden = !review || !nav.canHandoff || localReview || (nav.external && !nav.handoff);
  outside.querySelector('span').textContent = nav.handoff ? 'Open in default browser' : 'Review in default browser…';
  byId('question').textContent = localReview ? 'Open this local project?' :
      nav.external ? 'Open in your default browser?' : newTab ? privateTab ? 'Open link in a new private tab?' : 'Open link in a new tab?' : 'Open this address?';
  byId('read').hidden = nav.external || localReview;
  byId('local').hidden = !localReview;
  const summary = byId('reviewSummary');
  const cancelReview = byId('cancelReview');
  cancelReview.textContent = sensitive ? "Don't send" : 'Cancel';
  cancelReview.classList.toggle('primary', sensitive);
  byId('search-review').hidden = !sensitive;
  byId('reviewDetails').hidden = sensitive;
  if (sensitive) {
    byId('question').textContent = 'This search may contain a secret';
    summary.textContent = 'Nothing has been sent. The search engine (' + new URL(nav.review).hostname + ') may keep your words. Remove passwords or keys first. Review search checks the destination without sending it.';
    cancelReview.setAttribute('aria-describedby', 'question reviewSummary');
  } else if (nav.handoff) {
    const reason = nav.signIn ? 'Only the previous site’s home page will open, not the sign-in link. Sign in there if needed. ' :
      (nav.remembered ? 'You chose to always open this site in your default browser. ' : '') +
      (nav.shortened ? 'The address was shortened to leave out private details. The page may be different. ' : '');
    summary.textContent = (privateTab ? 'Your default browser may keep a record of this Private visit. ' : '') +
      reason + 'Your default browser uses its own cookies and sign-ins.';
  } else {
    summary.textContent = localReview
      ? 'Runs scripts from this local project in an isolated tab with downloads blocked.'
      : interactive
        ? 'Browse runs scripts and temporary cookies in this tab. Reader Mode and other options are under More ways to open.'
        : 'Reader Mode loads text without scripts or cookies. Your request is shared with the site.';
  }
  if (!sensitive) cancelReview.removeAttribute('aria-describedby');
  const primaryId = localReview ? 'local' : nav.external ? 'outside' : interactive ? 'browse' : 'read';
  const primaryActions = byId('primaryActions');
  const secondaryActions = byId('secondaryActions');
  for (const id of openingActions) {
    const btn = byId(id);
    if (sensitive) btn.hidden = true;
    const isPrimary = id === primaryId;
    btn.classList.toggle('primary', isPrimary);
    const group = isPrimary ? primaryActions : secondaryActions;
    if (btn.parentElement !== group) group.append(btn);
  }
  const hasSecondary = openingActions.some(id => id !== primaryId && !byId(id).hidden);
  byId('moreWays').hidden = !hasSecondary;
  if (review && !sameReview) {
    byId('moreWays').open = false;
    byId('reviewDetails').open = false;
  }
  if (!sameReview) setApproval(review);
  // A passive notice must not interrupt typing or re-enable an edited review.
  if (!sameHome && !sameReview && !(samePage && document.activeElement === address)) {
    address.value = next.active === 'Web' ? (project ? current.origin : nav.current) : next.active ? next.active === 'Guide' ? 'qhfixture://localhost/guide' : 'qhfixture://localhost/app' :
      nav.review || (nav.message && !nav.loading && sameTab ? address.value : '');
    address.title = sensitive || (home && nav.message) ? '' : address.value;
    if (sameTab && (home || web) && previous.nav.sensitiveSearch && previous.nav.review && !nav.review) {
      address.value = new URL(previous.nav.review).searchParams.get('q') ?? '';
    }
    startSearch.value = home && !privateTab ? address.value : '';
    suggest('');
    startSearch.setCustomValidity('');
    address.setCustomValidity('');
  }
  renderArticle(current);
  renderNotices(privateTab, failed);
  renderDownloads();
  renderTabs(next);
  renderPolicy(next);
  renderStart(next, !byId('home').hidden);
  renderLibrary(next, library, privateTab, web && !project);
  if (home && !sameHome && (!sameTab || byId('scratch')?.hidden)) focusAddress();
  byId('erase').hidden = document.activeElement !== address || !address.value;
  window.writingRender?.(canWrite || siteSelection ? next : {...next, writing:false, ollama:false}, (home && canWrite) || siteSelection, !!next.writing && !privateTab);
  if (review && !sameReview) (sensitive ? cancelReview : byId('question')).focus();
  if (sameTab && web && previous.nav.review && !previous.nav.loading && !nav.review && !nav.loading) {
    if (previous.nav.handoff && !external.hidden) moreTools.focus();
    else focusAddress();
  }
  if (openedPanel) (openingDownloads && !byId('downloads').hidden ? byId('downloadHeading') : tabFilter).focus({preventScroll:true});
  if (failed) {
    address.setCustomValidity('This page could not open. Close the window and try again.');
    address.reportValidity();
  }
  reportChrome();
}
window.updatePage = ({id, nav, saved, sitePrefs, title, audible}) => {
  const page = state?.readers?.find(reader => reader.current);
  if (!page?.live || String(id) !== page.id || state.active !== 'Web' || state.resources || state.libraryOpen || state.siteSelection) return;
  if (nav.loading && !state.nav.loading) {
    closeFind();
    forgetQuestions(({tab}) => tab === page.id);
  }
  if (nav.loading !== state.nav.loading) tabLoading(tabNodes.get('select-tab:' + page.id), !!nav.loading);
  if (tabMenu.classList.contains('open') && (nav.loading || byId('bookmark').getAttribute('aria-pressed') !== String(!!saved))) closePopup(true);
  state.nav = nav;
  if (sitePrefs) {
    const previous = state.sitePrefs;
    state.sitePrefs = sitePrefs;
    renderSiteTools(page.private);
    const changed = sitePrefs.notice !== previous?.notice;
    if (changed) renderNotices(page.private, false);
    if (changed || sitePrefs.handoffReason !== previous?.handoffReason) reportChrome();
  }
  byId('back').disabled = !nav.back;
  byId('forward').disabled = !nav.forward;
  showLoading(!!nav.loading);
  reportPageError(page.local ? null : nav);
  const url = nav.current || '';
  window.updateTab({id:page.id, origin:url && new URL(url).origin, title, audible});
  address.title = url;
  if (document.activeElement !== address) address.value = url;
  showProtocol(url);
  updateBookmark(saved);
};
// The native toolbar is only as tall as the fixed header while a page is open.
// Report the height of any chrome below the header so the toolbar can grow.
let reportedChrome = 0;
function reportChrome() {
  const header = document.querySelector('header');
  let bottom = header.getBoundingClientRect().bottom;
  for (const id of ['askBar', 'handoffBar', 'splitBar', 'studioStatus']) {
    const extra = byId(id);
    if (extra.hidden) continue;
    const style = getComputedStyle(extra);
    bottom = Math.max(bottom, extra.getBoundingClientRect().bottom + (parseFloat(style.marginBottom) || 0));
  }
  const notices = byId('notices');
  if (notices.scrollHeight > notices.clientHeight) bottom = notices.getBoundingClientRect().bottom;
  if (popup && document.querySelector('main').hidden) bottom = Math.max(bottom,popup.getBoundingClientRect().bottom + 6);
  const height = Math.ceil(bottom - header.getBoundingClientRect().top);
  if (!(height >= 82) || height === reportedChrome) return;
  reportedChrome = height;
  send('chrome-height:' + height);
}
window.addEventListener('resize', () => {
  if (popup) positionPopup();
  if (state) reportChrome();
});
function cycleFocus(backwards, fromPage = false) {
  const tabs = !issueBar.hidden ? issueReason : document.querySelector('#tabs [role="tab"][tabindex="0"]') ?? document.querySelector('nav [data-action="new"]');
  const messages = ['askBar','handoffBar','splitBar','studioStatus','message','sessionRestore','resourceNotice'].map(byId)
    .filter(node => !node.closest('[hidden]') && node.textContent.trim());
  const panel = byId('browserPanel');
  const page = panel.hidden ? null : state.resources ? tabFilter : state.libraryOpen ? byId('filter') :
    !byId('review').hidden ? byId(state.nav.sensitiveSearch ? 'cancelReview' : 'question') :
    !byId('loading').hidden ? byId('loading').querySelector('button') :
    !byId('home').hidden ? startSearch : !byId('privateHome').hidden ? byId('privateHome').querySelector('h1') : tabs;
  const regions = [tabs,address];
  if (messages.length) regions.push(messages[0]);
  if (page !== tabs) regions.push(page);
  const active = document.activeElement;
  const current = fromPage ? page : active.closest('nav') ? tabs : active.closest('section') ? address :
    messages.some(node => node.contains(active)) ? messages[0] : page;
  const target = regions[(regions.indexOf(current) + (backwards ? -1 : 1) + regions.length) % regions.length];
  closePopup();
  if (!target) return send('focus-page');
  if (target === address) return focusAddress();
  if (!target.matches('input,button,[tabindex]')) target.tabIndex = -1;
  target.focus();
}
document.addEventListener('keydown', event => {
  if (event.isComposing || !state || event.defaultPrevented || document.querySelector('dialog[open]')) return;
  const field = event.target === address || event.target === startSearch ? event.target : null;
  // WebKit can end composition before the Enter that chose the candidate.
  if ((field || event.target === quickFilter) && event.keyCode === 229) return;
  if (event.key === 'F6' && !event.ctrlKey && !event.metaKey && !event.altKey) {
    event.preventDefault();
    cycleFocus(event.shiftKey);
  } else if (event.key === 'F5') {
    event.preventDefault();
    if (!byId('reload').disabled) send('reload');
  } else if (!mac && !field && event.altKey && !event.ctrlKey && !event.shiftKey && /^Arrow(Left|Right)$/.test(event.key)) {
    event.preventDefault();
    byId(event.key === 'ArrowLeft' ? 'back' : 'forward').click();
  } else if (field && event.key === 'Enter') {
    event.preventDefault();
    if (!event.repeat) requestReview(field);
  } else if (field && !complete.hidden && !event.shiftKey && !event.altKey && !event.ctrlKey && !event.metaKey &&
      (event.key === 'ArrowUp' || event.key === 'ArrowDown' || (event.key === 'ArrowRight' && field.selectionStart === field.value.length))) {
    event.preventDefault();
    if (event.key === 'ArrowRight') acceptSuggestion(field);
    else suggest(field.value, event.key === 'ArrowUp' ? -1 : 1);
  } else if (event.altKey && event.key.toLowerCase() === 'u' && state.examples === true && state.resources && state.eligible && !byId('unload').hidden) {
    event.preventDefault();
    send('unload');
  } else if (event.key === 'Escape') {
    const original = state.nav.review ?? (state.active === 'Web' ? state.nav.current : state.active ? address.title : '');
    if (!issueBar.hidden) closeIssue(true);
    else if (!findBar.hidden) closeFind(true);
    else if (field && (field.value !== original || !complete.hidden || !field.validity.valid)) {
      address.value = original;
      byId('erase').hidden = field !== address || !original;
      if (!byId('home').hidden) startSearch.value = original;
      suggest('');
      address.setCustomValidity('');
      startSearch.setCustomValidity('');
      field.select();
      markEditing();
    } else if (!complete.hidden) suggest('');
    else if (state.libraryOpen && !byId('clearReview').hidden) byId('keepHistory').click();
    else if (state.libraryOpen) send('library');
    else if (state.resources) send('resources');
    else if (state.nav.review || state.nav.loading || state.nav.message) send('cancel');
    else return;
    event.preventDefault();
  } else if (!event.altKey && event.ctrlKey !== event.metaKey && event[shortcutModifier(event.key)]) {
    const current = state.readers?.find(reader => reader.current);
    const key = event.key.toLowerCase();
    if (/^[1-9]$/.test(key) && !event.shiftKey) {
      const tabs = byId('tabs').querySelectorAll('.label');
      tabs[key === '9' ? tabs.length - 1 : Number(key) - 1]?.click();
    } else if (key === 'tab') {
      const labels = Array.from(document.querySelectorAll('#tabs .label'));
      const index = labels.findIndex(button => button.getAttribute('aria-selected') === 'true');
      if (labels.length) labels[(index + (event.shiftKey ? -1 : 1) + labels.length) % labels.length].click();
    } else if (['=', '+', '-', '0'].includes(key) && !byId('zoom').hidden) {
      byId(key === '0' ? 'scale' : key === '-' ? 'zoomOut' : 'zoomIn').click();
    } else if (event.shiftKey) {
      if (key === 'a') {
        if (state.resources) tabFilter.focus();
        else send('resources');
      } else if (key === 'p' || key === 'n') send('new-private');
      else if (key === 's' && !byId('splitButton').hidden) send('split-toggle');
      else if (key === 't' && !byId('reopen').hidden) send('reopen');
      else return;
    } else switch (key) {
      case 'f':
        if (state.resources) tabFilter.focus();
        else if (state.libraryOpen) byId('filter').focus();
        else if (!byId('findButton').hidden) openFind();
        else return;
        break;
      case 'l': focusAddress(); break;
      case 't': send('new'); break;
      case historyKey.toLowerCase(): if (!current?.private) send('library'); break;
      case 'd': if (!byId('bookmark').hidden) send('bookmark'); break;
      case 'r': if (!byId('reload').disabled && !byId('reload').hidden) send('reload'); break;
      case 'w':
        if (current) send('close-tab:' + current.id);
        else if (fixtures(state).includes(state.active)) send('close-' + state.active);
        break;
      default: return;
    }
    event.preventDefault();
  }
});
// The window calls this for keys it received while a page had the focus, and
// for its menu. An open dialog keeps its keys, as it does for real ones.
window.pressKey = (key, shiftKey) => {
  if (document.body.inert) return;
  const dialog = document.querySelector('dialog[open]');
  if (key === 'F6') {
    if (state && !dialog) cycleFocus(shiftKey, true);
    return;
  }
  const target = dialog ?? document.activeElement ?? document.body;
  const event = new KeyboardEvent('keydown', {key, shiftKey, [shortcutModifier(key)]: true, bubbles: true, cancelable: true});
  if (target.dispatchEvent(event) && key === 'z') document.execCommand(shiftKey ? 'redo' : 'undo');
};
send('ready');
