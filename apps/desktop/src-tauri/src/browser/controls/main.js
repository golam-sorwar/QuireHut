// Where the tabs stand and how much of the bars shows. The page gets the rest of the window.
const root = document.documentElement;
const line = byId('line');
const sideEdge = byId('sideEdge');
const splitLine = byId('splitLine');
const RAIL = 52, GAP = 6;
const pageInFront = () => document.querySelector('main').hidden;
// Only where the page can lie over the toolbar is there room beside it.
const canStandAside = () => !!state?.view && state.overPage === true;
const wideEnough = () => window.innerWidth >= 700;
function sideWidth() {
  if (!canStandAside() || !state.view.side) return 0;
  // A name needs more room than a symbol while someone types it.
  if (state.view.rail || !wideEnough()) return renaming ? 180 : RAIL;
  return Math.min(state.view.width, Math.floor(window.innerWidth / 2));
}
const viewCommands = {side:['side-on','side-off'], rail:['side-rail-on','side-rail-off'], compact:['compact-on','compact-off']};
function setView(part, on) {
  send(viewCommands[part][on ? 0 : 1]);
  // The bars stay while they have the keyboard, so it goes back to the page.
  if (part === 'compact' && on && pageInFront()) toPage();
}
function toPage() {
  document.activeElement?.blur();
  barsUntil = wholeUntil = 0;
  overBars = false;
  reportChrome();
  send('focus-page');
}
// Compact view: one line with the trusted name of the site. Its words come from the program, never from the page.
let barsUntil = 0, barsTimer = 0, wholeUntil = 0, overBars = false, lastSites = '';
function showBars(time) {
  barsUntil = Math.max(barsUntil, performance.now() + time);
  clearTimeout(barsTimer);
  barsTimer = setTimeout(reportChrome, barsUntil - performance.now() + 20);
}
// The keyboard is on its way here. A hidden control could not take it.
function revealBars() {
  if (root.dataset.bars === 'all') return;
  wholeUntil = performance.now() + 1000;
  showBars(1000);
  reportChrome();
}
function panesInView() {
  const current = state.readers?.find(reader => reader.current);
  const other = state.active === 'Web' && state.split && state.readers.find(reader => reader.id === state.split);
  const first = {url:state.nav.current ?? '', tab:current};
  if (!other) return [first];
  const second = {url:other.origin ?? '', tab:other};
  return state.splitLeft === state.split ? [second, first] : [first, second];
}
function renderLine() {
  const panes = panesInView().map(({url, tab}) => {
    const web = /^https?:/.test(url);
    const secure = url.startsWith('https:');
    const trouble = tab?.current && !issue.hidden ? issue.querySelector('span').textContent : '';
    const word = trouble || (tab?.local ? 'Local project' : !web ? '' : secure ? 'Secure connection' : 'Not secure');
    return {site:web ? new URL(url).host : plain(url) || 'No address', word, symbol:secure && !trouble ? 'lock' : 'warning', inFront:!!tab?.current};
  });
  line.classList.toggle('loading', !!state.nav.loading);
  const sites = panes.map(pane => pane.site).join('\n');
  if (sites !== lastSites && lastSites && state.view?.compact) showBars(2000);
  lastSites = sites;
  const words = [root.classList.contains('private') && 'Private', ...panes.map(pane => [pane.site, pane.word].filter(Boolean).join(', '))].filter(Boolean);
  const label = words.join(' · ') + '. Show the bars (' + modKey + 'L)';
  const front = String(panes.findIndex(pane => pane.inFront));
  if (line.title === label && line.dataset.front === front) return;
  line.dataset.front = front;
  line.title = label;
  line.setAttribute('aria-label', label);
  line.replaceChildren(...(words[0] === 'Private' ? [element('b', 'Private')] : []), ...panes.map(pane => {
    const box = element('span', null, pane.inFront ? 'pane front' : 'pane');
    box.append(...control(null, '', pane.symbol).childNodes, hostName('span', pane.site), element('small', pane.word));
    return box;
  }));
}
// The whole bars while someone uses them, only the top one while something has to be said, otherwise the line.
function barsNeeded() {
  if (!state?.view?.compact || !pageInFront()) return 'all';
  if (performance.now() < wholeUntil || overBars || drag || (popup && popup !== commandBar) || !findBar.hidden || renaming ||
      (document.hasFocus() && document.activeElement?.closest('header, #notices'))) return 'all';
  const notice = ['askBar', 'issueBar', 'handoffBar', 'studioStatus'].some(id => !byId(id).hidden);
  return notice || performance.now() < barsUntil ? 'top' : 'line';
}
let reportedSide = 0, room = 0;
function placeBars() {
  // A dialog covers everything, so nothing moves behind it.
  const bars = overlayDialogs.size && root.dataset.bars || barsNeeded();
  const side = bars === 'all' ? sideWidth() : 0;
  root.dataset.bars = bars;
  root.classList.toggle('side', sideWidth() > 0);
  root.classList.toggle('rail', sideWidth() === RAIL);
  root.style.setProperty('--side', side + 'px');
  line.hidden = bars !== 'line';
  tabStrip.setAttribute('aria-orientation', vertical() ? 'vertical' : 'horizontal');
  // The strip at the side is too narrow for the words to find.
  if (vertical() === !!findBar.closest('nav')) {
    if (vertical()) moreTools.parentElement.prepend(findBar);
    else sideEdge.before(findBar);
  }
  sideEdge.hidden = !vertical();
  sideEdge.setAttribute('aria-valuemin', RAIL);
  sideEdge.setAttribute('aria-valuemax', 360);
  sideEdge.setAttribute('aria-valuenow', sideWidth());
  sideEdge.setAttribute('aria-valuetext', sideWidth() === RAIL ? 'Only symbols' : sideWidth() + ' pixels');
  if (side !== room) {
    room = side;
    revealActiveTab();
  }
}
function placeSplitLine(visible = !splitLine.hidden) {
  splitLine.hidden = !visible || !canStandAside() || typeof state.splitRatio !== 'number';
  if (splitLine.hidden) return;
  splitLine.style.left = room + Math.floor((window.innerWidth - room - GAP) * state.splitRatio / 100) + 'px';
  root.style.setProperty('--ratio', state.splitRatio);
  splitLine.setAttribute('aria-valuenow', state.splitRatio);
  splitLine.setAttribute('aria-valuetext', 'Left page ' + state.splitRatio + '%');
}
// A line between two parts moves with the pointer and the arrow keys.
function divider(node, move, settle, step, reset) {
  node.onpointerdown = event => {
    if (event.button !== 0) return;
    event.preventDefault();
    node.setPointerCapture(event.pointerId);
  };
  node.onpointermove = event => node.hasPointerCapture(event.pointerId) && move(event.clientX);
  node.onlostpointercapture = settle;
  node.ondblclick = reset;
  node.onkeydown = event => {
    if (event.altKey || event.ctrlKey || event.metaKey || !['ArrowLeft','ArrowRight','Home','End','Enter'].includes(event.key)) return;
    event.preventDefault();
    if (event.key === 'Enter') reset();
    else step(event.key);
  };
}
function setSide(width) {
  const view = state.view;
  const rail = width < 116;
  if (rail !== !!view.rail) send(viewCommands.rail[rail ? 0 : 1]);
  view.rail = rail;
  if (!rail) view.width = Math.max(180, Math.min(360, Math.round(width)));
  reportChrome();
}
let keptWidth = null;
function keepSide() {
  if (state.view.rail || state.view.width === keptWidth) return;
  keptWidth = state.view.width;
  send('side-width:' + keptWidth);
}
divider(sideEdge, x => wideEnough() && setSide(x), keepSide, key => {
  if (!wideEnough()) return;
  const {rail, width} = state.view;
  setSide(key === 'Home' ? RAIL : key === 'End' ? 360 : key === 'ArrowRight' ? rail ? 180 : width + 10 : width <= 180 ? RAIL : width - 10);
  keepSide();
}, () => {
  setSide(240);
  keepSide();
});
function setSplit(percent) {
  const ratio = Math.max(25, Math.min(75, Math.round(percent)));
  if (ratio === state.splitRatio) return;
  state.splitRatio = ratio;
  placeSplitLine();
  send('split-ratio:' + ratio);
}
divider(splitLine, x => setSplit((x - room - GAP / 2) / (window.innerWidth - room - GAP) * 100), null,
  key => setSplit(key === 'Home' ? 25 : key === 'End' ? 75 : state.splitRatio + (key === 'ArrowLeft' ? -5 : 5)), () => setSplit(50));
// The pointer on the line brings the bars back, after a moment so that passing by does nothing.
let hoverTimer = 0;
function hoverBars(over) {
  if (over === overBars || !state?.view?.compact) return clearTimeout(hoverTimer);
  clearTimeout(hoverTimer);
  hoverTimer = setTimeout(() => {
    overBars = over;
    reportChrome();
  }, over ? 150 : 400);
}
document.addEventListener('pointerover', event => hoverBars(!!event.target.closest('header, #notices')));
root.addEventListener('pointerleave', () => hoverBars(false));
// The keyboard came or went. What gets it next is known only afterwards.
for (const kind of ['focusin','focusout']) document.addEventListener(kind, () => state?.view?.compact && setTimeout(reportChrome));
window.addEventListener('blur', () => state?.view?.compact && reportChrome());
line.onclick = () => focusAddress();
// The tabs in reach. Those of a folded group wait until it is open.
const openTabs = () => Array.from(document.querySelectorAll('#tabs .label')).filter(label => !label.closest('[hidden]'));
// The site of a tab that can stay awake: a kept website, where this engine lets tabs sleep by themselves.
function awakeSite(tab) {
  if (!state.canSleep || !state.awake || !tab || tab.private || tab.local || tab.blank || (tab.current && state.awake.current === null)) return null;
  const host = hostOf(tab.origin || tab.title);
  return /^[a-z\d.-]+$/.test(host) ? host : null;
}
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
  const sameReview = review && sameTab && !nav.local && !byId('review').hidden &&
    previous.nav.serial === nav.serial && previous.nav.review === nav.review && previous.nav.canHandoff === nav.canHandoff &&
    previous.nav.handoff === nav.handoff && previous.nav.sensitiveSearch === nav.sensitiveSearch;
  const sensitive = review && nav.sensitiveSearch === true;
  const project = !!current?.local;
  const localReview = review && !!nav.local && !privateTab && nav.review.startsWith('http:');
  const live = !!current?.live;
  // Where this computer cannot show websites, the default browser is the way out.
  const offline = next.live === false && review && !localReview;
  const siteSelection = next.siteSelection === true && !privateTab && !panel;
  const canWrite = !privateTab && !project && !localReview && !live && !siteSelection;
  const home = !panel && !next.active && !review && !nav.loading;
  const sameHome = home && sameTab && !previous.active && !previous.resources && !previous.libraryOpen &&
    !previous.nav.review && !previous.nav.loading;
  const samePage = web && sameTab && previous.active === 'Web' && previous.nav.current === nav.current &&
    !previous.resources && !previous.libraryOpen;
  if (!samePage && !sameHome && !sameReview) closePopup();
  if (!samePage && current) asked.delete(current.id);
  if (!sameTab) profileMessage = '';
  state = next;
  root.classList.toggle('private', privateTab);
  keptWidth = next.view?.width ?? null;
  forgetQuestions(({tab}) => !web || (tab !== current?.id && tab !== next.split));
  document.querySelector('main').hidden = !!next.active && !panel;
  placeBars();
  byId('home').hidden = !home || privateTab || !!next.blankStart;
  if (sameHome && previous.blankStart && !byId('home').hidden) startSearch.value = address.value;
  byId('pinWriter').hidden = !canWrite || !next.writing || !next.pinWriting;
  byId('privateHome').hidden = !home || !privateTab;
  byId('review').hidden = !review;
  byId('loading').hidden = !nav.loading || panel || web;
  const openedPanel = next.resources && byId('panel').hidden;
  byId('panel').hidden = !next.resources;
  if (!sameTab) closeIssue();
  reportPageError(web && live && !project && !siteSelection ? nav : null);
  byId('writingButton').hidden = !canWrite;
  byId('reopen').hidden = !next.canReopen || privateTab;
  byId('zoom').hidden = !web;
  byId('findButton').hidden = !web || !(live || project) || siteSelection;
  byId('printButton').hidden = !web || !live || siteSelection;
  renderExports();
  if (!sameTab || byId('findButton').hidden) closeFind();
  showZoom(next.zoom ?? 100);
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
  another.title = another.hidden ? '' : live ? 'Duplicate tab' + (current.label && ' · ' + current.label) :
    'Open another session · ' + (current.label || 'Session ' + current.id);
  another.querySelector('span').textContent = live ? 'Duplicate tab' : 'Open another session';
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
      ' available to restore. A page loads when you open its tab.' +
      (sessionInfo.available === false ? ' The saved list cannot be changed.' : '');
  } else byId('sessionRestoreText').textContent = '';
  // Split View controls & live status announcement.
  const splitTarget = next.split ? (next.readers ?? []).find(r => r.id === next.split) : null;
  const beside = (next.readers ?? []).some(r => !r.current && r.private === privateTab && (r.loaded || r.suspended));
  const splitBtn = byId('splitButton');
  splitBtn.hidden = panel || library || !beside;
  splitBtn.setAttribute('aria-pressed', String(Boolean(splitTarget)));
  splitBtn.title = (splitTarget ? 'Close split view' : 'Split view') + ' (' + shiftMod + 'S)';
  splitBtn.setAttribute('aria-label', splitTarget ? 'Close split view' : 'Split view');
  splitBtn.querySelector('span').textContent = splitBtn.getAttribute('aria-label');
  renderSplit();
  byId('darkenButton').hidden = !web || panel || privateTab;
  byId('compactButton').hidden = !next.view;
  byId('compactButton').setAttribute('aria-pressed', String(!!next.view?.compact));
  renderSiteTools(privateTab);
  renderSitePrefsList(next.sitePrefs ?? {});
  byId('destination').textContent = review ? nav.review : '';
  byId('warning').hidden = !review || !nav.review.startsWith('http:');
  byId('question').setAttribute('aria-describedby', byId('warning').hidden ? 'destination reviewSummary' : 'destination warning reviewSummary');
  byId('localMode').hidden = !localReview;
  byId('webDisclosure').hidden = localReview || nav.handoff;
  byId('signInHelp').hidden = !nav.canHandoff || nav.handoff;
  byId('outsideOnly').hidden = !nav.handoff;
  const outside = byId('outside');
  outside.hidden = !review || !nav.canHandoff || localReview || (nav.external && !nav.handoff && !offline);
  outside.querySelector('span').textContent = nav.handoff || offline ? 'Open in default browser' : 'Review in default browser…';
  byId('question').textContent = localReview ? 'Open this local project?' : nav.external || offline ? 'Open in your default browser?' :
    'Open this address?';
  byId('local').hidden = !localReview;
  const summary = byId('reviewSummary');
  const cancelReview = byId('cancelReview');
  cancelReview.textContent = sensitive ? "Don't send" : 'Cancel';
  cancelReview.classList.toggle('primary', sensitive);
  byId('search-review').hidden = !sensitive;
  byId('reviewDetails').hidden = sensitive;
  if (sensitive) {
    byId('question').textContent = 'This search may contain a secret';
    summary.textContent = 'Nothing has been sent. The search engine (' + new URL(nav.review).hostname + ') may keep your words. Remove passwords or keys first.' + (offline ? ' Review search checks the destination without sending it.' : '');
    byId('search-review').textContent = offline ? 'Review search' : 'Search anyway';
    cancelReview.setAttribute('aria-describedby', 'question reviewSummary');
  } else if (nav.handoff) {
    const reason = nav.signIn ? 'Only the previous site’s home page will open, not the sign-in link. Sign in there if needed. ' :
      (nav.remembered ? 'You chose to always open this site in your default browser. ' : '') +
      (nav.shortened ? 'The address was shortened to leave out private details. The page may be different. ' : '');
    summary.textContent = (offline ? (plain(next.liveReason) || 'Websites can’t open in this window on this computer.') + ' ' : '') +
      (privateTab ? 'Your default browser may keep a record of this Private visit. ' : '') +
      (nav.words ? 'Only the search engine opens. Type your words again there. ' : reason) + 'Your default browser uses its own cookies and sign-ins.';
  } else if (localReview) {
    summary.textContent = 'Runs scripts from this local project in an isolated tab with downloads blocked.';
  } else if (offline) {
    summary.textContent = (plain(next.liveReason) || 'Websites can’t open in this window on this computer.') +
      ' Your default browser uses its own cookies and sign-ins.';
  } else summary.textContent = 'Opening this address shares your request with the site.';
  if (!sensitive) cancelReview.removeAttribute('aria-describedby');
  if (sensitive) byId('local').hidden = outside.hidden = true;
  if (review && !sameReview) byId('reviewDetails').open = false;
  if (!sameReview) setApproval(review);
  // A passive notice must not interrupt typing or re-enable an edited review.
  if (!sameHome && !sameReview && !(samePage && document.activeElement === address)) {
    address.value = next.active === 'Web' ? (project ? current.origin : nav.current) : next.active ? next.active === 'Guide' ? 'qhfixture://localhost/guide' : 'qhfixture://localhost/app' :
      nav.words || nav.review || (nav.message && !nav.loading && sameTab ? address.value : '');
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
  renderProfiles();
  renderMemory(next);
  renderStart(next, !byId('home').hidden, home && !privateTab);
  renderLibrary(next, library, privateTab, web && !project);
  if (home && !sameHome && (!sameTab || byId('scratch')?.hidden)) focusAddress();
  byId('erase').hidden = !document.hasFocus() || document.activeElement !== address || !address.value;
  window.writingRender?.(canWrite || siteSelection ? next : {...next, writing:false, ollama:false}, (home && canWrite) || siteSelection, !!next.writing && !privateTab);
  if (review && !sameReview) (sensitive ? cancelReview : byId('question')).focus();
  if (sameTab && web && previous.nav.review && !previous.nav.loading && !nav.review && !nav.loading) {
    if (previous.nav.handoff && !external.hidden) moreTools.focus();
    else focusAddress();
  }
  if (openedPanel) tabFilter.focus({preventScroll:true});
  if (failed) {
    address.setCustomValidity('This page could not open. Close the window and try again.');
    address.reportValidity();
  }
  reportChrome();
}
if (!mac) byId('capture').querySelector('[data-action="capture-page"]').remove();
// A page becomes a file only when it is there. One that loads or did not open would leave an empty file.
function renderExports() {
  const ready = state.nav.complete;
  for (const button of [byId('savePdf'), ...byId('capture').querySelectorAll('button')]) {
    if (!ready && document.activeElement === button) byId('printButton').focus();
    button.disabled = !ready;
  }
  byId('savePdf').hidden = byId('capture').hidden = byId('printButton').hidden;
}
function showZoom(zoom) {
  byId('zoomIn').disabled = zoom >= 300;
  byId('zoomOut').disabled = zoom <= 50;
  byId('scale').textContent = zoom + '%';
  byId('scale').setAttribute('aria-label', 'Reset zoom, currently ' + byId('scale').textContent);
}
window.updatePage = next => {
  const {id, nav, zoom, saved, sitePrefs, awake, groups, title, audible, failed} = next;
  const page = state?.readers?.find(reader => reader.current);
  if (!page?.live || String(id) !== page.id || state.active !== 'Web' || state.resources || state.libraryOpen || state.siteSelection) return;
  if (nav.loading && !state.nav.loading) {
    closeFind();
    forgetQuestions(({tab}) => tab === page.id);
    asked.delete(page.id);
  }
  if (nav.loading !== state.nav.loading) tabLoading(tabNodes.get('select-tab:' + page.id), !!nav.loading);
  if (tabMenu.classList.contains('open') && (nav.loading || byId('bookmark').getAttribute('aria-pressed') !== String(!!saved))) closePopup(true);
  state.nav = nav;
  state.awake = awake;
  const transferChanged = updateTransfer(next);
  if (groups) state.groups = groups;
  renderArticle(page);
  if (zoom) {
    state.zoom = zoom;
    showZoom(zoom);
  }
  const previous = state.sitePrefs;
  if (sitePrefs) {
    state.sitePrefs = sitePrefs;
    renderSiteTools(page.private);
  }
  if (transferChanged || state.sitePrefs?.notice !== previous?.notice) renderNotices(page.private, false);
  byId('back').disabled = !nav.back;
  byId('forward').disabled = !nav.forward;
  renderExports();
  showLoading(!!nav.loading);
  reportPageError(page.local ? null : nav);
  reportChrome();
  const url = nav.current || '';
  window.updateTab({id:page.id, origin:/^https?:/.test(url) ? new URL(url).origin : url, title, audible, failed});
  address.title = url;
  if (document.activeElement !== address) address.value = url;
  showProtocol(url);
  updateBookmark(saved);
};
// The native toolbar is only as tall as the fixed header while a page is open.
// Report the height of any chrome below the header so the toolbar can grow.
let reportedChrome = 0;
function reportChrome() {
  if (!state) return;
  if (pageInFront()) renderLine();
  placeBars();
  placeSplitLine();
  // The strip is drawn before the page makes room for it or takes the room back.
  if (room !== reportedSide) send('chrome-side:' + room);
  reportedSide = room;
  const header = document.querySelector('header');
  let bottom = header.getBoundingClientRect().bottom;
  for (const id of ['askBar', 'issueBar', 'handoffBar', 'splitBar', 'studioStatus']) {
    const extra = byId(id);
    if (extra.hidden) continue;
    const style = getComputedStyle(extra);
    bottom = Math.max(bottom, extra.getBoundingClientRect().bottom + (parseFloat(style.marginBottom) || 0));
  }
  const notices = byId('notices');
  if (notices.scrollHeight > notices.clientHeight) bottom = notices.getBoundingClientRect().bottom;
  const height = Math.ceil(bottom - header.getBoundingClientRect().top);
  splitLine.style.top = height + 'px';
  if (!(height >= 28) || height === reportedChrome) return;
  reportedChrome = height;
  send('chrome-height:' + height);
}
window.addEventListener('resize', () => {
  if (popup) positionPopup();
  // After the menu has its new place, because Linux shows only that part of the toolbar.
  if (overlaid) reportPanel();
  if (state) reportChrome();
});
function cycleFocus(backwards, fromPage = false) {
  revealBars();
  const tabs = document.querySelector('#tabs [role="tab"][tabindex="0"]') ?? document.querySelector('nav [data-action="new"]');
  const messages = ['askBar','issueBar','handoffBar','splitBar','studioStatus','message','sessionRestore','resourceNotice'].map(byId)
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
  } else if (field && suggestions.isOpen() && !event.shiftKey && !event.altKey && !event.ctrlKey && !event.metaKey &&
      (event.key === 'ArrowUp' || event.key === 'ArrowDown' || (event.key === 'ArrowRight' && field.selectionStart === field.value.length))) {
    event.preventDefault();
    if (event.key === 'ArrowRight') acceptSuggestion(field);
    else suggest(field.value, event.key === 'ArrowUp' ? -1 : 1);
  } else if (event.altKey && event.key.toLowerCase() === 'u' && state.examples === true && state.resources && state.eligible && !byId('unload').hidden) {
    event.preventDefault();
    send('unload');
  } else if (event.key === 'Escape') {
    const original = state.nav.review ?? (state.active === 'Web' ? state.nav.current : state.active ? address.title : '');
    if (!issueBar.hidden && (!field || issueBar.contains(document.activeElement))) closeIssue(true);
    else if (!findBar.hidden) closeFind(true);
    else if (field && (field.value !== original || suggestions.isOpen() || !field.validity.valid)) {
      address.value = original;
      byId('erase').hidden = field !== address || !original;
      if (!byId('home').hidden) startSearch.value = original;
      suggest('');
      address.setCustomValidity('');
      startSearch.setCustomValidity('');
      field.select();
      markEditing();
    } else if (suggestions.isOpen()) suggest('');
    else if (state.libraryOpen && !byId('clearReview').hidden) byId('keepHistory').click();
    else if (state.libraryOpen) send('library');
    else if (state.resources) send('resources');
    else if (state.nav.review || state.nav.loading || state.nav.message) send('cancel');
    else if (state.view?.compact && pageInFront()) toPage();
    else return;
    event.preventDefault();
  } else if (!event.altKey && event.ctrlKey !== event.metaKey && event[shortcutModifier(event.key)]) {
    const current = state.readers?.find(reader => reader.current);
    const key = event.key.toLowerCase();
    if (mac && !event.shiftKey && (key === '[' || key === ']')) {
      byId(key === '[' ? 'back' : 'forward').click();
    } else if (/^[1-9]$/.test(key) && !event.shiftKey) {
      const tabs = openTabs();
      tabs[key === '9' ? tabs.length - 1 : Number(key) - 1]?.click();
    } else if (key === 'tab') {
      const labels = openTabs();
      const index = labels.findIndex(button => button.getAttribute('aria-selected') === 'true');
      if (labels.length) labels[(index + (event.shiftKey ? -1 : 1) + labels.length) % labels.length].click();
    } else if (['=', '+', '-', '0'].includes(key) && !byId('zoom').hidden) {
      byId(key === '0' ? 'scale' : key === '-' ? 'zoomOut' : 'zoomIn').click();
    } else if (event.shiftKey) {
      if (key === 'a') {
        if (state.resources) tabFilter.focus();
        else send('resources');
      } else if (key === 'p' || key === 'n') send('new-private');
      else if (key === 'r' && !byId('reload').disabled && !byId('reload').hidden) send('reload-fresh');
      else if (key === 'g' && !byId('findButton').hidden && findBar.hidden) openFind();
      else if (key === 'g' && !byId('findButton').hidden) findMatch(true);
      else if (key === 's' && !byId('splitButton').hidden) send('split-toggle');
      else if (key === 't' && !byId('reopen').hidden) send('reopen');
      else if (key === 'k') toggleCommandBar();
      else if (key === 'd' && state.view) setView('compact', !state.view.compact);
      else return;
    } else switch (key) {
      case 'f':
        if (state.resources) tabFilter.focus();
        else if (state.libraryOpen) byId('filter').focus();
        else if (!byId('findButton').hidden) openFind();
        else return;
        break;
      case 'l': focusAddress(); break;
      case 'g':
        if (byId('findButton').hidden) return;
        if (findBar.hidden) openFind();
        else findMatch(false);
        break;
      case 'j': toggleDownloads(); break;
      case 'p': if (!byId('printButton').hidden) send('print'); break;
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
