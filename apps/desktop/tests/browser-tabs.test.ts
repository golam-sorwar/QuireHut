// @vitest-environment node
import { Window, type HTMLElement, type HTMLInputElement, type HTMLSelectElement, type HTMLTextAreaElement } from 'happy-dom';
import { describe, expect, it, onTestFinished } from 'vitest';
import toolbar from './browser-toolbar';
import writing from '../src-tauri/src/browser/writing.html?raw';

function setup(platform?: string, observed?: Map<HTMLElement, () => void>) {
  const block = (): never => {
    throw new Error('The toolbar cannot fetch content');
  };
  const dom = new Window({
    url: 'qhcontrols://localhost/browser',
    settings: {
      disableJavaScriptFileLoading: true,
      fetch: { interceptor: { beforeAsyncRequest: block, beforeSyncRequest: block } },
    },
  }) as Window & {
    render(snapshot: object, failed: boolean): void;
    updateResources(snapshot: object): void;
    updatePage(snapshot: object): void;
    ownerDisconnected(): void;
    updateTab(snapshot: object): void;
    askPage(question: object): void;
    downloadChanged(event: { id: string; download: object | null }): void;
    pressKey(key: string, shift: boolean): void;
    findResult(result: { id: string; count: number }): void;
    rewriteResult(value: { text: string; error: string }): void;
  };
  onTestFinished(() => dom.close());
  const sent: string[] = [];
  if (platform) Object.defineProperty(dom.navigator, 'platform', { value: platform });
  if (observed) {
    Object.defineProperty(dom, 'ResizeObserver', {
      value: class {
        constructor(private readonly notify: () => void) {}
        observe(node: HTMLElement) {
          observed.set(node, this.notify);
        }
      },
    });
  }
  Object.assign(dom, { ipc: { postMessage: (command: string) => sent.push(command) } });
  dom.document.write(toolbar.replace('<!--WRITING-->', () => writing));
  for (const script of dom.document.querySelectorAll('script')) dom.eval(script.textContent);
  const el = (selector: string) => dom.document.querySelector<HTMLElement>(selector)!;
  const click = (selector: string) => el(selector).click();
  const action = (name: string) => '[data-action="' + name + '"]';
  const tabMenu = (id: string) => {
    el('#tabs ' + action('select-tab:' + id)).dispatchEvent(
      new dom.MouseEvent('contextmenu', { bubbles: true, cancelable: true }),
    );
    return el('#tabMenu.open');
  };
  const address = el('#address') as HTMLInputElement;
  const key = (key: string, ctrlKey = true, shiftKey = false) =>
    address.dispatchEvent(new dom.KeyboardEvent('keydown', { key, bubbles: true, cancelable: true, ctrlKey, shiftKey }));
  const press = (key: string, shiftKey = false) =>
    dom.document.activeElement!.dispatchEvent(
      new dom.KeyboardEvent('keydown', { key, bubbles: true, cancelable: true, shiftKey }),
    );
  const reader = {
    id: '47',
    title: 'example.org',
    current: true,
    private: false,
    pinned: false,
    loaded: true,
    keep: false,
    eligible: true,
    blank: false,
  };
  const readers = [reader, { ...reader, id: '52', current: false, title: 'example.net' }];
  const library = {
    available: true,
    saved: false,
    recording: false,
    bookmarks: [{ id: '25', url: 'https://example.net/docs' }],
    history: [],
  };
  const nav = {
    current: 'https://example.org/',
    serial: 1,
    loading: false,
    message: '',
    review: null,
    external: false,
    canHandoff: false,
    handoff: false,
    back: false,
    forward: false,
  };
  const base = {
    nav,
    active: 'Web',
    examples: false,
    readers,
    library,
    writing: true,
    ollama: true,
    unloaded: false,
    loaded: [],
    resources: false,
    libraryOpen: false,
    canReopen: false,
  };
  const render = (overrides: object = {}) => dom.render({ ...base, ...overrides }, false);
  render();
  expect(sent).toEqual(['ready']);
  sent.length = 0;
  return { dom, sent, click, el, action, tabMenu, key, press, address, reader, readers, nav, library, render };
}

describe('Reader keyboard navigation', () => {
  it('cycles in both directions through visible regions without opening a tab or submitting an address', () => {
    const { dom, el, press, address, reader, render, sent, nav } = setup();
    const blank = { active: null, nav: { ...nav, current: null }, readers: [{ ...reader, blank: true, loaded: false }] };
    render(blank);
    expect(dom.document.activeElement === address).toBe(true);
    for (const selector of ['#startSearch', '#tabs [role="tab"]', '#address']) {
      expect(press('F6')).toBe(false);
      expect(dom.document.activeElement === el(selector)).toBe(true);
    }
    render({ ...blank, sessionNotice: 'Could not save tabs.' });
    press('F6');
    expect(dom.document.activeElement === el('#message')).toBe(true);
    press('F6');
    render({ ...blank, sessionNotice: 'Try again.' });
    expect(dom.document.activeElement === el('#startSearch')).toBe(true);
    press('F6', true);
    expect(dom.document.activeElement === el('#message')).toBe(true);
    press('F6', true);
    expect(dom.document.activeElement === address).toBe(true);
    render({ ...blank, blankStart: true });
    press('F6', true);
    expect(dom.document.activeElement === el('#tabs [role="tab"]')).toBe(true);
    press('F6', true);
    expect(dom.document.activeElement === address).toBe(true);
    expect(sent).toEqual([]);
  });

  it('hands focus to the page once and returns from the page without using stale toolbar focus', () => {
    const { dom, el, press, address, render, sent } = setup();
    render({ studioNotice: 'Sent to Markdown Studio.' });
    address.focus();
    press('F6');
    expect(dom.document.activeElement === el('#studioStatus')).toBe(true);
    press('F6');
    expect(sent).toEqual(['focus-page']);
    dom.pressKey('F6', false);
    expect(dom.document.activeElement === el('#tabs [role="tab"]')).toBe(true);
    press('F6', true);
    expect(sent).toEqual(['focus-page', 'focus-page']);
    dom.pressKey('F6', true);
    expect(dom.document.activeElement === el('#studioStatus')).toBe(true);
    render();
    dom.pressKey('F6', true);
    expect(dom.document.activeElement === address).toBe(true);
    el('#closeDraft').setAttribute('open', '');
    dom.pressKey('F6', false);
    expect(dom.document.activeElement === address).toBe(true);
  });

  it('restores both address fields and dismisses a suggestion with one Escape, except during composition', () => {
    const { dom, el, address, render, sent, press, nav } = setup();
    render({ active: null, nav: { ...nav, current: null } });
    const start = el('#startSearch') as HTMLInputElement;
    start.focus();
    start.value = 'exa';
    start.dispatchEvent(new dom.Event('input'));
    expect(el('#complete').hidden).toBe(false);
    start.dispatchEvent(new dom.KeyboardEvent('keydown', { key: 'Escape', bubbles: true, isComposing: true }));
    expect(start.value).toBe('exa');
    press('Escape');
    expect(start.value).toBe('');
    expect(address.value).toBe('');
    expect(el('#complete').hidden).toBe(true);
    render();
    address.focus();
    address.value = 'exa';
    address.dispatchEvent(new dom.Event('input'));
    press('Escape');
    expect(address.value).toBe(nav.current);
    expect(sent).toEqual([]);
  });

  it('filters All tabs locally and switches by ID once without opening a destination', () => {
    const { click, el, dom, press, sent } = setup();
    click('#resources');
    const filter = el('#quickFilter') as HTMLInputElement;
    expect(dom.document.activeElement === filter).toBe(true);
    filter.value = '.net';
    filter.dispatchEvent(new dom.Event('input'));
    expect(el('#allTabs [aria-current="true"]').hidden).toBe(true);
    filter.dispatchEvent(new dom.KeyboardEvent('keydown', { key: 'Enter', isComposing: true }));
    expect(sent).toEqual([]);
    expect(press('Enter')).toBe(false);
    expect(sent).toEqual(['select-tab:52']);
    expect(el('#resources').getAttribute('aria-expanded')).toBe('false');
    expect(filter.value).toBe('');
  });

  it('leaves Home and End to typed text and moves up from the All tabs filter to the last match', () => {
    const { click, el, dom, press, sent, action } = setup();
    click('#resources');
    const filter = el('#quickFilter') as HTMLInputElement;
    press('End');
    expect(dom.document.activeElement === el('#allTabs ' + action('select-tab:52'))).toBe(true);
    filter.focus();
    filter.value = 'example';
    filter.dispatchEvent(new dom.Event('input'));
    expect(press('Home')).toBe(true);
    expect(press('End')).toBe(true);
    expect(dom.document.activeElement === filter).toBe(true);
    press('ArrowUp');
    expect(dom.document.activeElement === el('#allTabs ' + action('select-tab:52'))).toBe(true);
    press('Escape');
    expect(dom.document.activeElement === el('#resources')).toBe(true);
    expect(sent).toEqual([]);
  });

  it('keeps the search and focused result in step with changes to a hundred open tabs', () => {
    const { click, el, dom, press, sent, reader, render, action } = setup();
    const readers = Array.from({ length: 100 }, (_, i) => ({
      ...reader,
      id: String(i + 1),
      current: i === 0,
      title: `chapter-${i + 1}.example.org`,
    }));
    render({ readers });
    click('#resources');
    const filter = el('#quickFilter') as HTMLInputElement;
    const popup = el('#allTabs');
    filter.value = 'CHAPTER';
    filter.dispatchEvent(new dom.Event('input'));
    filter.setSelectionRange(2, 4);
    popup.scrollTop = 500;
    const revised = readers.map((tab, i) => (i === 99 ? { ...tab, title: 'chapter-final.example.org' } : tab));
    render({ readers: revised });
    expect(dom.document.activeElement === filter).toBe(true);
    expect([filter.value, filter.selectionStart, filter.selectionEnd, popup.scrollTop]).toEqual(['CHAPTER', 2, 4, 500]);
    press('ArrowUp');
    const last = el('#allTabs ' + action('select-tab:100'));
    expect(last.textContent).toBe('chapter-final.example.org');
    expect(dom.document.activeElement === last).toBe(true);
    render({ readers: [revised[99], ...revised.slice(0, 99)] });
    expect(dom.document.activeElement === el('#allTabs button')).toBe(true);
    render({ readers: revised.slice(0, 99) });
    expect(dom.document.activeElement === filter).toBe(true);
    filter.value = 'https://chapter-99.example.org/';
    filter.dispatchEvent(new dom.Event('input'));
    press('Enter');
    expect(sent).toEqual(['select-tab:99']);
  });

  it('keeps Private and ordinary tab searches separate and dismisses an empty search without switching', () => {
    const { click, el, dom, press, sent, reader, render } = setup();
    const privateTab = { ...reader, id: '52', private: true, title: 'private.example.net' };
    const filter = el('#quickFilter') as HTMLInputElement;
    for (const current of [reader, privateTab]) {
      const other = current === reader ? privateTab : reader;
      render({ readers: [current, { ...other, current: false }] });
      click('#resources');
      filter.value = other.title;
      filter.dispatchEvent(new dom.Event('input'));
      expect(el('#allTabs [role="status"]').textContent).toBe('No matching tabs.');
      press('ArrowDown');
      press('Enter');
      expect(dom.document.activeElement === filter).toBe(true);
      expect(press('Escape')).toBe(false);
      expect(dom.document.activeElement === el('#resources')).toBe(true);
      expect(filter.value).toBe('');
      expect(el('#allTabs').textContent).not.toContain(current.title);
    }
    expect(sent).toEqual([]);
  });

  it('keeps focus on New private tab when the session popup updates', () => {
    const { click, el, dom, press, render, reader, sent } = setup();
    click('#moreTools');
    press('ArrowDown');
    render({ theme: 'dark' });
    expect(dom.document.activeElement === el('#extraTools [data-action="new-private"]')).toBe(true);
    render({ readers: [{ ...reader, live: true }] });
    expect(el('#profile h2').textContent).toBe('Session 47');
    expect(dom.document.activeElement === el('#extraTools [data-action="new-private"]')).toBe(true);
    press('Escape');
    expect(dom.document.activeElement === el('#moreTools')).toBe(true);
    expect(sent).toEqual([]);
  });

  it('returns from settings to the opener unless it disappeared', () => {
    const { click, el, dom, press, render, nav } = setup();
    click('#reading');
    expect(dom.document.activeElement === el('#readerSpacing')).toBe(true);
    el('#settingsSearch').focus();
    press('Escape');
    expect(dom.document.activeElement === el('#reading')).toBe(true);
    const home = { active: null, nav: { ...nav, current: null } };
    render(home);
    click('#customize');
    expect(dom.document.activeElement === el('#blankStart')).toBe(true);
    el('#settingsSearch').focus();
    press('Escape');
    expect(dom.document.activeElement === el('#customize')).toBe(true);
    click('#customize');
    render({ ...home, blankStart: true });
    click('#closeSettings');
    expect(dom.document.activeElement === el('#moreTools')).toBe(true);
  });

  it('searches settings over a page and restores browsing when the panel closes', () => {
    const { click, el, dom, sent, render, nav, press } = setup();
    render({ active: null, nav: { ...nav, loading: true } });
    click('#moreTools');
    click('#openSettings');
    render();
    expect(sent).toEqual(['overlay-open']);
    const filter = el('#settingsSearch') as HTMLInputElement;
    expect(dom.document.activeElement === filter).toBe(true);
    filter.value = 'line spacing';
    filter.dispatchEvent(new dom.Event('input'));
    expect(el('#browserTheme').closest('.group')?.hasAttribute('hidden')).toBe(true);
    expect(el('#readerSpacing').closest('.group')?.hasAttribute('hidden')).toBe(false);
    const spacing = el('#readerSpacing') as HTMLSelectElement;
    spacing.value = 'loose';
    spacing.dispatchEvent(new dom.Event('change'));
    render({ readerSpacing: 'loose' });
    expect(el('#preferences').hidden).toBe(true);
    press('Escape');
    expect(filter.value).toBe('');
    expect(el('#preferences').hidden).toBe(false);
    press('Escape');
    expect(dom.document.activeElement === el('#moreTools')).toBe(true);
    expect(sent).toEqual(['overlay-open', 'reader-spacing:loose', 'overlay-close']);
  });

  it('keeps the unfinished address on a blank tab when settings change', () => {
    const { click, render, nav, address, el, dom } = setup();
    const blank = { active: null, nav: { ...nav, current: null }, blankStart: true };
    render(blank);
    address.value = 'unfinished search';
    address.dispatchEvent(new dom.Event('input'));
    click('#openSettings');
    render({ ...blank, searchEngine: 'bing' });
    click('#closeSettings');
    expect(address.value).toBe('unfinished search');
    render({ ...blank, blankStart: false });
    expect((el('#startSearch') as HTMLInputElement).value).toBe(address.value);
  });

  it('moves a shortcut by pointer without also opening it', () => {
    const { dom, el, render, library, sent } = setup();
    const bookmarks = [...library.bookmarks, { id: '31', url: 'https://example.org/other' }];
    render({ bookmarksBar: true, library: { ...library, bookmarks } });
    const source = el('#bookmarkShelf button');
    Object.defineProperty(dom.document, 'elementFromPoint', {
      value: (x: number) => (x === 100 ? el('#bookmarkShelf button:last-child') : el('#bookmarkShelf')),
    });
    const drag = (move: number, end: number) => {
      for (const [type, clientX] of [
        ['pointerdown', 0],
        ['pointermove', move],
        ['pointerup', end],
      ] as const) {
        source.dispatchEvent(new dom.PointerEvent(type, { pointerId: 1, bubbles: true, button: 0, clientX }));
      }
      source.dispatchEvent(new dom.MouseEvent('click', { bubbles: true, detail: 1 }));
    };
    drag(3, 3);
    drag(100, 120);
    expect(sent).toEqual([]);
    drag(100, 100);
    expect(sent).toEqual(['move-bookmark:25:31']);
  });

  it('saves a shortcut once on Enter and leaves no shortcuts on a private tab', () => {
    const { click, el, sent, press, render, nav, reader, dom } = setup();
    const blank = { active: null, nav: { ...nav, current: null }, bookmarksBar: true };
    render(blank);
    click('#addShortcut');
    const field = el('#shortcutAddress') as HTMLInputElement;
    field.value = 'https://example.org/guide';
    expect(press('Enter')).toBe(false);
    expect(el('#shortcutEditor').hasAttribute('open')).toBe(false);
    expect(sent).toEqual(['overlay-open', 'overlay-close', 'add-bookmark:https://example.org/guide']);
    expect(el('#bookmarkShelf').hidden).toBe(false);
    render({ ...blank, readers: [{ ...reader, private: true }] });
    expect(el('#bookmarkShelf').textContent).toBe('');
    expect(el('#favoriteLinks .links').textContent).toBe('');
    expect(el('#erase').hidden).toBe(true);
    click('#openSettings');
    const filter = el('#settingsSearch') as HTMLInputElement;
    filter.value = 'new tabs and startup';
    filter.dispatchEvent(new dom.Event('input'));
    expect(el('#preferences').hidden).toBe(true);
    expect(el('#noSettings').hidden).toBe(false);
  });

  it('cycles only through local suggestions without submitting and ignores repeated Enter', () => {
    const { dom, el, address, render, library, sent, press } = setup();
    const history = [
      { id: '35', url: 'https://example.net/docs' },
      { id: '36', url: 'https://example.edu/' },
    ];
    render({ library: { ...library, recording: true, history } });
    address.focus();
    address.value = 'exa';
    address.dispatchEvent(new dom.Event('input'));
    press('ArrowDown');
    expect(el('#complete').textContent).toBe('https://example.edu/');
    press('ArrowUp');
    expect(el('#complete').textContent).toBe('https://example.net/docs');
    expect(address.value).toBe('exa');
    expect(sent).toEqual([]);
    render({ library: { ...library, recording: true, history: [{ id: '37', url: 'https://example.net/docs/intro' }] } });
    address.value = 'https://example.net/docs';
    address.dispatchEvent(new dom.Event('input'));
    expect(el('#complete').textContent).toBe('https://example.net/docs/intro');
    const engine = el('#engine') as HTMLSelectElement;
    engine.value = 'bing';
    engine.dispatchEvent(new dom.Event('change'));
    const words = 'বাংলা 日本語 العربية ภาษาไทย فارسی 10.5';
    address.value = words;
    address.dispatchEvent(new dom.Event('input'));
    press('Enter');
    address.dispatchEvent(new dom.KeyboardEvent('keydown', { key: 'Enter', bubbles: true, repeat: true }));
    expect(sent).toEqual(['engine:bing', 'visit:bing:' + words]);
    expect(dom.document.activeElement === address).toBe(false);
  });

  it('leaves declined search words editable only in the originating tab', () => {
    const { dom, el, address, render, reader, nav, sent, press } = setup();
    const blank = { active: null, readers: [{ ...reader, loaded: false, blank: true }], nav: { ...nav, current: null } };
    const search = { ...blank.nav, review: 'https://www.bing.com/search?q=synthetic+example', sensitiveSearch: true };
    render(blank);
    render({ ...blank, nav: search });
    expect(el('#reviewSummary').textContent).toContain('www.bing.com');
    press('Escape');
    render(blank);
    expect(dom.document.activeElement === address).toBe(true);
    expect(address.value).toBe('synthetic example');
    expect(address.title).not.toContain('synthetic');
    render({ ...blank, nav: search });
    render({ ...blank, readers: [{ ...reader, id: '88', private: true }] });
    expect(address.value).toBe('');
    expect(sent).toEqual(['cancel']);
  });

  it('keeps both shortcuts for private tabs and avoids treating them as a new ordinary window', () => {
    const { key, sent } = setup();
    key('n', true, true);
    key('p', true, true);
    expect(key('n')).toBe(true);
    expect(sent).toEqual(['new-private', 'new-private']);
  });

  it('warns about Private visits before opening and returns to More on cancellation', () => {
    const { dom, el, reader, render, sent, press, nav } = setup();
    const readers = [{ ...reader, private: true }];
    render({ readers });
    el('#moreTools').click();
    el('#external').focus();
    el('#external').click();
    const handoff = { ...nav, review: nav.current, handoff: true, external: true, canHandoff: true, serial: 2 };
    render({ readers, active: null, nav: handoff });
    expect(el('#reviewSummary').textContent).toContain('may keep a record');
    expect(el('#question').getAttribute('aria-describedby')).toContain('reviewSummary');
    press('Escape');
    render({ readers });
    expect(dom.document.activeElement === el('#moreTools')).toBe(true);
    expect(el('#moreTools').getAttribute('aria-expanded')).toBe('false');
    expect(sent).toEqual(['external:47', 'cancel']);
    render({ active: null, nav: handoff });
    expect(el('#reviewSummary').textContent).not.toContain('Private');
  });

  it('keeps an edited review unapproved on a repeat update and returns focus when closing More', () => {
    const { dom, el, nav, render, address, sent, click, press } = setup();
    click('#moreTools');
    expect(el('#moreTools').getAttribute('aria-expanded')).toBe('true');
    press('Escape');
    expect(dom.document.activeElement === el('#moreTools')).toBe(true);
    expect(el('#moreTools').getAttribute('aria-expanded')).toBe('false');
    const review = { active: null, nav: { ...nav, review: nav.current, serial: 3 } };
    render(review);
    address.focus();
    address.value = 'edited';
    address.dispatchEvent(new dom.Event('input'));
    render({ ...review, sessionNotice: 'Notice' });
    expect(dom.document.activeElement === address).toBe(true);
    expect(address.value).toBe('edited');
    click('#read');
    press('Escape');
    expect(address.value).toBe(nav.current);
    click('#read');
    expect(sent).toEqual([]);
    press('Escape');
    expect(sent).toEqual(['cancel']);
  });

  it.each(['Linux x86_64', 'Win32', 'MacIntel'])('uses only the platform shortcut for tab commands on %s', (platform) => {
    const { dom, address, sent } = setup(platform);
    const mac = platform === 'MacIntel';
    const mod = { ctrlKey: !mac, metaKey: mac };
    const wrong = { ctrlKey: mac, metaKey: !mac };
    const shortcut = (key: string, modifiers: { ctrlKey?: boolean; metaKey?: boolean; altKey?: boolean; shiftKey?: boolean }) =>
      address.dispatchEvent(new dom.KeyboardEvent('keydown', { key, ...modifiers, bubbles: true, cancelable: true }));
    for (const key of ['w', 't', '9', 'l', 'r']) expect(shortcut(key, wrong)).toBe(true);
    expect(shortcut('w', { ctrlKey: true, metaKey: true })).toBe(true);
    expect(shortcut('w', { ...mod, altKey: true })).toBe(true);
    expect(shortcut('Tab', { metaKey: true })).toBe(true);
    expect(sent).toEqual([]);
    expect(shortcut('w', mod)).toBe(false);
    expect(shortcut('Tab', { ctrlKey: true })).toBe(false);
    expect(shortcut('Tab', { ctrlKey: true, shiftKey: true })).toBe(false);
    dom.pressKey('w', false);
    dom.pressKey('Tab', true);
    dom.pressKey('n', true);
    expect(sent).toEqual(['close-tab:47', 'select-tab:52', 'select-tab:52', 'close-tab:47', 'select-tab:52', 'new-private']);
  });

  it('reserves Command-H for Hide and uses Command-Y for history on a Mac', () => {
    const { dom, address, sent, el } = setup('MacIntel');
    const cmd = (key: string) =>
      address.dispatchEvent(new dom.KeyboardEvent('keydown', { key, metaKey: true, bubbles: true, cancelable: true }));
    expect(cmd('h')).toBe(true);
    expect(cmd('y')).toBe(false);
    expect(el('#libraryButton').title).toContain('⌘Y');
    expect(sent).toEqual(['library']);
  });
});

describe('Temporary browser sessions', () => {
  it('distinguishes unnamed sessions and keeps names separate from trusted addresses when navigating', () => {
    const { dom, el, nav, sent, click, render, readers, address } = setup();
    const tabs = readers.map((r) => ({ ...r, live: true, origin: 'https://example.org', title: 'https://example.org' }));
    render({ readers: tabs });
    const names = Array.from(dom.document.querySelectorAll('#tabs .label'), (tab) => tab.textContent);
    expect(names).toHaveLength(2);
    expect(new Set(names).size).toBe(2);
    expect(names[0]).toContain('example.org');
    render({ readers: [{ ...tabs[0], label: '<b>Desk</b>' }, tabs[1]] });
    expect(el('#another').hidden).toBe(false);
    expect(el('#another').title).toContain('Desk');
    click('#another');
    expect(sent).toEqual(['duplicate-tab:47']);
    address.focus();
    address.value = 'pending query';
    dom.updatePage({ id: '47', nav: { ...nav, current: 'https://next.example.org' }, saved: false });
    expect(address.value).toBe('pending query');
    address.blur();
    expect(address.value).toBe('https://next.example.org');
    expect(el('#tabs .label').textContent).toContain('<b>Desk</b>');
    expect(el('#tabs .label').title).toContain('https://next.example.org');
    expect(dom.document.querySelector('#tabs b')).toBeNull();
  });

  it('updates redirected background origins without interrupting the foreground address', () => {
    const { dom, readers, address, el, render, click, sent } = setup();
    const tabs = readers.map((r) => ({ ...r, live: true, origin: 'https://example.org' }));
    render({ readers: tabs });
    address.focus();
    address.value = 'still typing';
    dom.updateTab({ id: '52', origin: 'https://next.example.org' });
    expect(address.value).toBe('still typing');
    expect(el('#tabs').textContent).toContain('next.example.org');
    render({ readers: tabs, resources: true });
    click('[data-session="52"]');
    expect(el('#sessionEditor').hasAttribute('open')).toBe(true);
    dom.updateTab({ id: '52', origin: 'https://third.example.org' });
    expect(el('#sessionEditor').hasAttribute('open')).toBe(false);
    expect(el('#list').textContent).toContain('third.example.org');
    dom.updateTab({ id: '777', origin: 'https://gone.example.org' });
    expect(el('#tabs').textContent).not.toContain('gone.example.org');
    expect(sent).toEqual([]);
  });

  it.each(['local', 'live'])('edits a %s session name without losing typing to memory updates', (kind) => {
    const { dom, el, reader, render, click, sent } = setup();
    const page = {
      ...reader,
      [kind]: true,
      origin: kind === 'live' ? 'https://example.org' : 'http://localhost:3000',
      label: 'Work',
    };
    const options = { resources: true, active: 'Web', readers: [page] };
    render(options);
    click('[data-session="47"]');
    const name = el('#sessionName') as HTMLInputElement;
    expect(name.value).toBe('Work');
    expect(dom.document.activeElement === name).toBe(true);
    name.value = 'New: 🥭';
    dom.updateResources({ ...options, readers: [{ ...page, pinned: true }] });
    expect(name.value).toBe('New: 🥭');
    name.dispatchEvent(new dom.KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }));
    expect(sent).toEqual(['label-tab:47:New: 🥭']);
    expect(name.value).toBe('');
    click('[data-session="47"]');
    name.value = ' ';
    click('#saveSession');
    expect(sent[1]).toBe('label-tab:47:');
  });

  it('rejects invalid names without truncating, checks the active transfer and never resets an obsolete tab', () => {
    const { dom, reader, render, click, el, sent } = setup();
    const page = { ...reader, live: true, origin: 'https://example.org' };
    render({ resources: true, readers: [page] });
    click('[data-session="47"]');
    const name = el('#sessionName') as HTMLInputElement;
    for (const invalid of ['x'.repeat(41), 'po\u202Ertal', 'bo\u200Bok']) {
      name.value = invalid;
      click('#saveSession');
      expect(sent).toEqual([]);
    }
    name.value = '🌤'.repeat(40);
    click('#saveSession');
    expect(sent).toEqual(['label-tab:47:' + '🌤'.repeat(40)]);
    click('[data-session="47"]');
    dom.downloadChanged({ id: '47', download: { phase: 'receiving', bytes: 3, name: 'copy.pdf' } });
    expect(el('#resetSession').hasAttribute('disabled')).toBe(true);
    click('#resetSession');
    dom.downloadChanged({ id: '47', download: null });
    expect(el('#resetSession').hasAttribute('disabled')).toBe(false);
    click('#resetSession');
    expect(sent.slice(1)).toEqual(['reset-tab:47']);
    click('[data-session="47"]');
    render({ resources: true, readers: [{ ...page, id: '49' }] });
    expect(el('#sessionEditor').hasAttribute('open')).toBe(false);
    click('#resetSession');
    expect(sent).toHaveLength(2);
  });

  it('discloses a private session name, origin and controls only on that tab', () => {
    const { dom, reader, render, el, click, sent } = setup();
    const page = { ...reader, live: true, origin: 'https://example.org', label: 'Regular' };
    const hidden = {
      ...page,
      id: '55',
      private: true,
      current: false,
      label: 'Private name',
      origin: 'https://secret.org',
      title: 'https://secret.org',
    };
    render({ resources: true, readers: [page, hidden] });
    for (const id of ['#tabs', '#list']) {
      expect(el(id).textContent).not.toContain('Private name');
      expect(el(id).textContent).not.toContain('secret.org');
    }
    expect(dom.document.querySelector('[data-session="55"], [data-action="duplicate-tab:55"]')).toBeNull();
    render({
      resources: true,
      readers: [
        { ...page, current: false },
        { ...hidden, current: true },
      ],
    });
    expect(dom.document.querySelector('[data-session="47"]')).toBeNull();
    click('[data-session="55"]');
    expect((el('#sessionName') as HTMLInputElement).value).toBe('Private name');
    render({ resources: true, readers: [page, hidden] });
    expect((el('#sessionName') as HTMLInputElement).value).toBe('');
    expect(el('#sessionEditor').textContent).not.toContain('secret.org');
    expect(sent).toEqual([]);
  });

  it('requires an unchanged review for choosing the current or a new session', () => {
    const { dom, nav, render, click, el, address, sent } = setup();
    const review = { ...nav, review: 'https://example.org/', interactive: true, reuse: true, serial: 50 };
    render({ active: null, nav: review });
    expect(el('#browse').textContent).toContain('Browse in this tab');
    expect(el('#reuseNote').textContent).toContain('unsaved');
    expect(el('#fresh').hidden).toBe(false);
    address.value = 'edited';
    address.dispatchEvent(new dom.Event('input'));
    click('#fresh');
    expect(sent).toEqual([]);
    render({ active: null, nav: review });
    click('#fresh');
    click('#browse');
    expect(sent).toEqual(['fresh:50']);
    render({ active: null, nav: { ...review, reuse: false } });
    expect(el('#fresh').hidden).toBe(true);
    expect(el('#reuseNote').hidden).toBe(true);
    expect(el('#browse').textContent).toBe('Browse');
    click('#fresh');
    expect(sent).toHaveLength(1);
  });
});

describe('Native Browser downloads', () => {
  const transfer = {
    phase: 'receiving',
    name: 'report.pdf',
    origin: 'https://files.example.org',
    bytes: 1024,
    total: 4096,
    message: '',
  };

  it('updates the live tab in place and shows a saved state only after native verification', () => {
    const { dom, reader, render, el, address, click, sent } = setup();
    const update = (download: object | null) => dom.downloadChanged({ id: reader.id, download });
    update(transfer);
    expect(el('#downloadButton').hidden).toBe(true);
    render({ readers: [{ ...reader, live: true }] });
    expect(el('#downloadButton').hidden).toBe(true);
    address.focus();
    address.value = 'my draft';
    address.setSelectionRange(1, 3);
    update({ ...transfer, phase: 'choosing' });
    expect(el('#downloadButton').textContent).toContain('Save as');
    update(transfer);
    expect(el('#downloadButton').textContent).toBe('25%');
    expect(el('#downloadButton').getAttribute('aria-label')).toContain('Downloading');
    expect(dom.document.activeElement === address).toBe(true);
    expect(address.value).toBe('my draft');
    expect(address.selectionStart).toBe(1);
    expect(address.selectionEnd).toBe(3);
    update({ ...transfer, total: null });
    expect(el('#downloadButton').textContent).toBe('1 KiB');
    update({ ...transfer, bytes: 4096 });
    expect(el('#downloadButton').textContent).not.toContain('Saved');
    update({ ...transfer, phase: 'verifying' });
    expect(el('#downloadButton').textContent).toBe('Verifying');
    update({ ...transfer, phase: 'done' });
    expect(el('#downloadButton').textContent).toBe('Saved');
    expect(sent).toEqual([]);
    click('#downloadButton');
    expect(sent).toEqual(['resources']);
    update(null);
    expect(el('#downloadButton').hidden).toBe(true);
  });

  it('keeps focus and addresses the original tab while a background download progresses', () => {
    const { dom, readers, render, el, click, sent, action } = setup();
    const update = (download: object | null) => dom.downloadChanged({ id: '52', download });
    const tabs = readers.map((r) => ({ ...r, live: true }));
    render({ readers: tabs });
    update(transfer);
    expect(el('#downloadButton').hidden).toBe(true);
    render({ resources: true, readers: tabs.map((r) => ({ ...r, download: r.current ? null : transfer })) });
    expect(el('#downloads').hidden).toBe(false);
    expect(el('#downloads').textContent).toContain('1 KiB of 4 KiB');
    expect(el('#downloads').textContent).toContain(transfer.origin);
    const cancel = el(action('cancel-download:52'));
    cancel.focus();
    update({ ...transfer, bytes: 2048, total: null });
    expect(dom.document.activeElement === cancel).toBe(true);
    expect(el('#downloads progress').hasAttribute('value')).toBe(false);
    update({ ...transfer, phase: 'verifying' });
    expect(el('#downloads progress').hidden).toBe(true);
    expect(el('#downloads').textContent).toContain('Verifying');
    expect(dom.document.activeElement === cancel).toBe(true);
    cancel.click();
    expect(sent).toEqual(['cancel-download:52']);
    update({ ...transfer, phase: 'cancelled' });
    expect(el('#downloads').textContent).toContain('Cancelled');
    click(action('dismiss-download:52'));
    expect(sent).toEqual(['cancel-download:52', 'dismiss-download:52']);
    update(null);
    expect(el('#downloads').hidden).toBe(true);
    expect(el('#transfers').childElementCount).toBe(0);
    update(null);
    expect(sent).toHaveLength(2);
  });

  it('keeps names and errors inert and offers manual recovery without retrying or launching files', () => {
    const { dom, reader, render, el, click, sent, action } = setup();
    const download = {
      ...transfer,
      phase: 'failed',
      name: '<img src=x> report\u202Efdp.exe',
      message: '<a href="file:///tmp">Denied</a>',
    };
    render({ resources: true, readers: [{ ...reader, live: true, download }] });
    expect(el('#downloads').textContent).toContain('<img src=x> reportfdp.exe');
    expect(el('#downloads').textContent).toContain(download.message);
    expect(el('#downloads').textContent).toContain('original link');
    expect(dom.document.querySelector('#downloads img, #downloads a')).toBeNull();
    expect(dom.document.querySelector(action('cancel-download:47'))).toBeNull();
    expect(sent).toEqual([]);
    click(action('dismiss-download:47'));
    expect(sent).toEqual(['dismiss-download:47']);
    render({ readers: [{ ...reader, id: '90', live: true }] });
    dom.downloadChanged({ id: '47', download });
    expect(el('#downloadButton').hidden).toBe(true);
    expect(el('#downloads').textContent).not.toContain('report');
  });

  it('never shows another private tab’s download or mixes public and private transfers', () => {
    const { dom, reader, render, el, sent } = setup();
    const tabs = [reader, { ...reader, private: true, id: '51' }, { ...reader, private: true, id: '53' }];
    const show = (current: string, resources = true) =>
      render({
        resources,
        readers: tabs.map((r) => ({
          ...r,
          current: r.id === current,
          live: true,
          download: { ...transfer, name: r.id + '.pdf', origin: 'https://files' + r.id + '.example.org' },
        })),
      });
    for (const id of ['51', '47', '53']) {
      show(id);
      expect(el('#downloads').textContent).toContain(id + '.pdf');
      for (const other of tabs.filter((r) => r.id !== id)) {
        dom.downloadChanged({ id: other.id, download: { ...transfer, name: 'background-secret.pdf' } });
        expect(el('#downloads').textContent).not.toContain(other.id + '.pdf');
        expect(el('#downloads').textContent).not.toContain('files' + other.id + '.example.org');
        expect(el('#downloads').textContent).not.toContain('background-secret');
      }
    }
    show('47', false);
    expect(el('#transfers').childElementCount).toBe(0);
    expect(sent).toEqual([]);
  });
});

describe('Browser tabs and library', () => {
  it('starts on a local new tab without demonstration content and handles ordinary search terms', () => {
    const { dom, el, address, key, reader, nav, sent, click, render, action } = setup();
    const blank = { active: null, nav: { ...nav, current: null }, readers: [{ ...reader, blank: true, loaded: false }] };
    render(blank);
    expect(el('#home').textContent).not.toContain('Admin');
    expect(dom.document.querySelector(action('Guide'))).toBeNull();
    expect(dom.document.activeElement === address).toBe(true);
    const start = el('#startSearch') as HTMLInputElement;
    address.value = 'Admin';
    address.dispatchEvent(new dom.Event('input'));
    expect(start.value).toBe('Admin');
    expect(sent).toEqual([]);
    key('Enter', false);
    start.value = 'Laravel setup';
    start.dispatchEvent(new dom.Event('input'));
    expect(address.value).toBe('Laravel setup');
    click('#go');
    expect(sent).toEqual(['visit:duckduckgo:Admin', 'visit:duckduckgo:Laravel setup']);
    render({ ...blank, examples: true });
    click(action('Guide'));
    expect(sent.at(-1)).toBe('Guide');
  });

  it('shows local favorites and opt-in session recents, with no silent navigation or private hints', () => {
    const { dom, el, address, key, reader, library, nav, sent, click, render, action } = setup();
    const blank = {
      active: null,
      nav: { ...nav, current: null },
      readers: [{ ...reader, blank: true, loaded: false }],
      library: { ...library, recording: true, history: [{ id: '37', url: 'https://example.edu/school' }] },
    };
    render(blank);
    expect(el('#favoriteLinks').textContent).toContain('example.net/docs');
    expect(el('#recentLinks').hidden).toBe(true);
    address.value = 'exa';
    address.dispatchEvent(new dom.Event('input'));
    expect(el('#complete').textContent).toContain('example.net/docs');
    expect(address.value).toBe('exa');
    address.setSelectionRange(3, 3);
    key('ArrowRight', false);
    expect(address.value).toBe('https://example.net/docs');
    expect(sent).toEqual([]);
    click('#favoriteLinks ' + action('visit-bookmark:25'));
    click('#customize');
    click('#showFavorites');
    click('#showRecent');
    render({ ...blank, showFavorites: false, showRecent: true });
    expect(el('#favoriteLinks').hidden).toBe(true);
    expect(el('#recentLinks').textContent).toContain('example.edu/school');
    click('#closeSettings');
    click('#recentLinks ' + action('visit-history:37'));
    expect(sent).toEqual([
      'visit-bookmark:25',
      'overlay-open',
      'favorites-off',
      'recent-on',
      'overlay-close',
      'visit-history:37',
    ]);
    render({ ...blank, readers: [{ ...blank.readers[0], private: true }], showRecent: true });
    expect(el('#home').textContent).not.toContain('example.edu');
    address.value = 'exa';
    address.dispatchEvent(new dom.Event('input'));
    expect(el('#complete').hidden).toBe(true);
    expect(el('#complete').textContent).toBe('');
  });

  it.each(['#address', '#startSearch'])('waits for a separate Enter after composing text in %s', (selector) => {
    const { dom, el, nav, render, sent } = setup();
    render({ active: null, nav: { ...nav, current: null } });
    const field = el(selector) as HTMLInputElement;
    field.focus();
    field.value = '東京 বাংলা 서울';
    field.dispatchEvent(new dom.InputEvent('input', { isComposing: true }));
    const enter = { key: 'Enter', bubbles: true, cancelable: true };
    for (const ime of [{ isComposing: true }, { keyCode: 229 }]) {
      const event = new dom.KeyboardEvent('keydown', { ...enter, ...ime });
      field.dispatchEvent(event);
      expect(event.defaultPrevented).toBe(false);
      expect(sent).toEqual([]);
    }
    field.dispatchEvent(new dom.InputEvent('input'));
    field.dispatchEvent(new dom.KeyboardEvent('keydown', enter));
    expect(sent).toEqual(['visit:duckduckgo:東京 বাংলা 서울']);
  });

  it('offers interactive browsing only after native permission and retains Reader Mode as an alternative', () => {
    const { dom, el, address, nav, sent, click, render } = setup();
    const pending = { ...nav, review: 'https://example.org/', serial: 2 };
    render({ active: null, nav: pending });
    expect(el('#browse').hidden).toBe(true);
    click('#browse');
    render({ active: null, nav: { ...pending, interactive: true, external: true } });
    expect(el('#browse').hidden).toBe(true);
    render({ active: null, nav: { ...pending, interactive: true } });
    expect(el('#browse').hidden).toBe(false);
    expect(el('#read').hidden).toBe(false);
    expect(el('#browse').classList.contains('primary')).toBe(true);
    address.value = 'example.edu';
    address.dispatchEvent(new dom.Event('input'));
    click('#browse');
    expect(sent).toEqual([]);
    render({ active: null, nav: { ...pending, interactive: true, serial: 3 } });
    click('#browse');
    click('#browse');
    click('#read');
    expect(sent).toEqual(['browse:3']);
  });

  it('reviews links without reusing the original sign-in or starting a request on display', () => {
    const { el, reader, nav, sent, click, render, key } = setup();
    const review = 'https://other.example.org/class';
    const proposal = { ...nav, interactive: true, review, serial: 21, newTab: true };
    const source = { ...reader, live: true };
    render({ active: null, readers: [source], nav: proposal });
    expect(el('#question').textContent).toBe('Open link in a new tab?');
    expect(el('#destination').textContent).toBe(review);
    expect(el('#browse').textContent).toContain('Browse in new tab');
    expect(el('#linkNote').hidden).toBe(false);
    expect(el('#reuseNote').hidden).toBe(true);
    expect(el('#fresh').hidden).toBe(true);
    expect(sent).toEqual([]);
    key('Escape', false);
    expect(sent).toEqual(['cancel']);
    render({ active: null, readers: [{ ...source, private: true }], nav: { ...proposal, serial: 23 } });
    expect(el('#question').textContent).toBe('Open link in a new private tab?');
    click('#browse');
    click('#browse');
    click('#outside');
    expect(sent).toEqual(['cancel', 'browse:23']);
    render({ active: 'Web', readers: [source], nav });
    expect(el('#linkNote').hidden).toBe(true);
    expect(el('#destination').textContent).toBe('');
  });

  it('explains a blocked link without sending a query, exposing page markup or opening anything', () => {
    const { dom, reader, render, nav, address, sent, el, click, key } = setup();
    const live = { ...reader, live: true };
    const blocked = { ...nav, blocked: true, message: 'Blocked <a>content</a>. Review the current site.' };
    render({ readers: [live] });
    address.focus();
    address.value = 'unfinished search';
    address.setSelectionRange(2, 5);
    dom.updatePage({ id: '47', nav: blocked, saved: false });
    expect(address.value).toBe('unfinished search');
    expect(address.selectionStart).toBe(2);
    expect(address.selectionEnd).toBe(5);
    expect(el('#issueStatus').textContent).toBe(blocked.message);
    expect(el('#loadIssue').tagName).toBe('BUTTON');
    expect(el('#loadIssue').textContent).toContain('Blocked');
    expect(el('#loadIssue').getAttribute('aria-expanded')).toBe('false');
    click('#loadIssue');
    expect(el('#issueBar').hidden).toBe(false);
    expect(el('#issueReason').textContent).toBe(blocked.message);
    expect(dom.document.querySelector('#issueReason a')).toBeNull();
    expect(el('#loadIssue').getAttribute('aria-expanded')).toBe('true');
    expect(dom.document.activeElement === el('#issueReason')).toBe(true);
    key('Escape', false);
    expect(el('#issueBar').hidden).toBe(true);
    expect(dom.document.activeElement === el('#loadIssue')).toBe(true);
    click('#issueReview');
    expect(sent).toEqual([]);
    click('#loadIssue');
    click('#issueReview');
    expect(sent).toEqual(['external:47']);
    expect(el('#issueBar').hidden).toBe(true);
    render({
      active: null,
      readers: [live],
      nav: { ...nav, review: nav.current, external: true, handoff: true, canHandoff: true, serial: 24 },
    });
    expect(el('#destination').textContent).toBe(nav.current);
    expect(el('#loadIssue').hidden).toBe(true);
    expect(sent).toEqual(['external:47']);
    click('#outside');
    expect(sent).toEqual(['external:47', 'outside:24']);
  });

  it('retires failure details when navigating, switching tabs or entering another tool', () => {
    const { dom, reader, render, nav, sent, el, click } = setup();
    const live = { ...reader, live: true };
    const failure = { ...nav, message: 'Page could not load.' };
    const failed = { readers: [live], nav: failure };
    render(failed);
    expect(el('#loadIssue').textContent).toContain('Load failed');
    click('#findButton');
    const find = el('#findText') as HTMLInputElement;
    find.value = 'search in progress';
    click('#loadIssue');
    click('#issueClose');
    expect(el('#findBar').hidden).toBe(false);
    expect(find.value).toBe('search in progress');
    click('#loadIssue');
    dom.updatePage({ id: '52', nav, saved: false });
    expect(el('#issueBar').hidden).toBe(false);
    dom.updatePage({ id: '47', nav: { ...nav, loading: true }, saved: false });
    expect(el('#issueBar').hidden).toBe(true);
    expect(el('#issueReason').textContent).toBe('');
    expect(el('#issueStatus').textContent).toBe('');
    expect(find.value).toBe('');
    render(failed);
    click('#loadIssue');
    render({ ...failed, readers: [{ ...live, id: '52', private: true }] });
    expect(el('#issueBar').hidden).toBe(true);
    click('#issueReview');
    for (const mode of [
      { resources: true },
      { libraryOpen: true },
      { siteSelection: true },
      { readers: [reader] },
      { readers: [{ ...reader, local: true }] },
    ]) {
      render({ ...failed, ...mode });
      expect(el('#loadIssue').hidden).toBe(true);
      expect(el('#issueReason').textContent).toBe('');
      click('#loadIssue');
      click('#issueReview');
    }
    expect(sent).toEqual([]);
  });

  it('keeps interactive navigation and mute isolated to the active tab and protects the address draft', () => {
    const { dom, el, address, reader, nav, sent, click, render, action } = setup();
    const live = { ...reader, live: true, muted: false };
    render({ readers: [live], nav: { ...nav, current: 'https://example.org', loading: true } });
    expect(el('main').hidden).toBe(true);
    expect(el('#writingButton').hidden).toBe(true);
    expect(el('#stop').hidden).toBe(false);
    click('#stop');
    dom.updatePage({ id: '52', nav: { ...nav, current: 'https://example.net' }, saved: true });
    expect(address.value).toBe('https://example.org');
    address.focus();
    address.value = 'my draft';
    address.setSelectionRange(3, 5);
    dom.updatePage({ id: '47', nav: { ...nav, current: 'https://example.edu', back: true, forward: true }, saved: true });
    expect(address.value).toBe('my draft');
    expect(address.selectionStart).toBe(3);
    expect(address.selectionEnd).toBe(5);
    expect(address.title).toBe('https://example.edu');
    expect(el('#bookmark').getAttribute('aria-pressed')).toBe('true');
    click('#back');
    click('#forward');
    click('#reload');
    render({
      resources: true,
      readers: [
        { ...live, current: false },
        { ...reader, id: '52' },
      ],
    });
    expect(dom.document.querySelector(action('unload-tab:47'))).toBeNull();
    expect(el('#list').textContent).toContain('interactive');
    click(action('mute-tab:47'));
    expect(sent).toEqual(['cancel', 'back', 'forward', 'reload', 'mute-tab:47']);
  });

  it('shows measured memory only where supported and preserves edits when a reader unloads', () => {
    const { dom, el, readers, render, sent, action } = setup();
    const options = {
      active: 'Web',
      resources: true,
      budgetSupported: true,
      policy: 'balanced',
      budget: 500,
      memory: 451,
      readers,
    };
    render(options);
    expect(el('#memory').textContent).toContain('451 MiB');
    const policy = el('#policy') as HTMLInputElement;
    policy.value = 'save';
    policy.dispatchEvent(new dom.Event('change'));
    const budget = el('#budget') as HTMLInputElement;
    budget.focus();
    budget.value = '321';
    dom.updateResources({ ...options, policy: 'save', memory: 537, readers: [readers[0], { ...readers[1], loaded: false }] });
    expect(el('#memory').textContent).toContain('above soft budget');
    expect(el('#summary').textContent).toContain('1 unloaded');
    expect(el(action('select-tab:52')).getAttribute('aria-label')).toContain('unloaded');
    expect(dom.document.activeElement === budget).toBe(true);
    expect(budget.value).toBe('321');
    budget.dispatchEvent(new dom.Event('change'));
    expect(sent).toEqual(['policy:save', 'budget:321']);
    render({ resources: true, budgetSupported: false, policy: 'keep' });
    expect(el('#budgetLabel').hidden).toBe(true);
    expect(el('#memory').hidden).toBe(true);
  });

  it('filters open tabs and activates the matching item from the keyboard', () => {
    const { dom, el, key, render, sent } = setup();
    key('a', true, true);
    render({ resources: true });
    const filter = el('#tabFilter') as HTMLInputElement;
    expect(dom.document.activeElement === filter).toBe(true);
    filter.value = 'example.net';
    filter.dispatchEvent(new dom.Event('input'));
    filter.dispatchEvent(new dom.KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }));
    expect(sent).toEqual(['resources', 'select-tab:52']);
    filter.value = 'example.gov';
    filter.dispatchEvent(new dom.Event('input'));
    expect(el('#noTabs').hidden).toBe(false);
    filter.dispatchEvent(new dom.KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }));
    expect(sent).toHaveLength(2);
  });

  it('allows native selection review only outside private browsing and panels', () => {
    const { dom, el, reader, render } = setup();
    const seen: boolean[] = [];
    Object.assign(dom, { writingRender: (state: { writing: boolean }, active: boolean) => seen.push(active && state.writing) });
    const live = { ...reader, live: true };
    render({ readers: [live] });
    render({ readers: [live], siteSelection: true });
    expect(el('#writingButton').hidden).toBe(true);
    render({ readers: [live], siteSelection: true, resources: true });
    render({ readers: [{ ...live, private: true }], siteSelection: true });
    expect(seen).toEqual([false, true, false, false]);
  });

  it.each(['live', 'local'])('finds text only on request in a %s tab and clears the query on switch', (kind) => {
    const { dom, el, key, render, sent, reader, click } = setup();
    const page = { ...reader, [kind]: true, origin: kind === 'live' ? 'https://example.org' : 'http://localhost:8000' };
    expect(el('#findButton').hidden).toBe(true);
    render({ readers: [page] });
    key('f');
    const field = el('#findText') as HTMLInputElement;
    expect(dom.document.activeElement === field).toBe(true);
    expect(field.dir).toBe('auto');
    field.value = '例: 🌿';
    field.dispatchEvent(new dom.Event('input'));
    expect(sent).toEqual([]);
    const enter = (shiftKey = false) =>
      field.dispatchEvent(new dom.KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true, shiftKey }));
    enter();
    expect(sent).toEqual(['find:例: 🌿']);
    dom.findResult({ id: '52', count: 4 });
    expect(el('#findCount').textContent).toBe('');
    dom.findResult({ id: '47', count: 3 });
    expect(el('#findCount').textContent).toBe('3 matches');
    enter();
    enter(true);
    click('#findClose');
    expect(sent).toEqual(['find:例: 🌿', 'find-next', 'find-prev', 'find-close']);
    expect(field.value).toBe('');
    click('#findButton');
    field.value = 'private phrase';
    render({ readers: [{ ...page, id: '52' }] });
    expect(el('#findBar').hidden).toBe(true);
    expect(field.value).toBe('');
    expect(sent).toHaveLength(4);
  });

  it('never sends a partial find query or forwards it as an address', () => {
    const { dom, el, key, render, sent, reader } = setup();
    render({ readers: [{ ...reader, live: true }] });
    key('f');
    const field = el('#findText') as HTMLInputElement;
    const paste = new dom.Event('paste', { cancelable: true });
    Object.assign(paste, { clipboardData: { getData: () => 'first\nsecond' } });
    field.dispatchEvent(paste);
    expect(paste.defaultPrevented).toBe(true);
    field.value = '🌿'.repeat(513);
    field.dispatchEvent(new dom.Event('input'));
    field.dispatchEvent(new dom.KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }));
    expect(sent).toEqual([]);
    key('Escape', false);
    expect(sent).toEqual(['find-close']);
  });

  it('switches and closes only the addressed reader and keeps shortcuts in the trusted toolbar', () => {
    const { el, click, action, sent, key, render } = setup();
    expect(el(action('select-tab:47')).getAttribute('aria-selected')).toBe('true');
    click(action('select-tab:52'));
    click(action('close-tab:52'));
    key('w');
    key('t');
    key('p', true, true);
    key('t', true, true);
    render({ canReopen: true });
    key('t', true, true);
    expect(sent).toEqual(['select-tab:52', 'close-tab:52', 'close-tab:47', 'new', 'new-private', 'reopen']);
  });

  it('opens a local project only from an explicit, unchanged native review', () => {
    const { dom, el, sent, render, nav, click, address, key } = setup();
    const review = 'http://localhost:8000/dashboard';
    const pending = { ...nav, external: true, local: true, review, serial: 15 };
    address.value = review;
    address.dispatchEvent(new dom.Event('input'));
    expect(sent).toEqual([]);
    key('Enter', false);
    expect(sent).toEqual(['visit:duckduckgo:' + review]);
    render({ active: null, nav: pending });
    expect(el('#question').textContent).toContain('project');
    expect(el('#destination').textContent).toBe(review);
    expect(el('#warning').hidden).toBe(false);
    expect(el('#localMode').hidden).toBe(false);
    expect(el('#localMode').textContent).toContain('Linux project preview');
    expect(el('#localMode').textContent).toContain('QuireHut-Project: allow');
    expect(el('#read').hidden).toBe(true);
    expect(el('#outsideOnly').hidden).toBe(true);
    expect(el('#writingButton').hidden).toBe(true);
    expect(el('#local').hidden).toBe(false);
    expect(el('#local').textContent).toContain('Open isolated session');
    expect(sent).toHaveLength(1);
    address.value = 'http://localhost:8001/';
    address.dispatchEvent(new dom.Event('input'));
    click('#local');
    click('#outside');
    expect(sent).toHaveLength(1);
    render({ active: null, nav: { ...pending, serial: 16 } });
    click('#read');
    click('#local');
    click('#local');
    click('#outside');
    expect(sent).toEqual(['visit:duckduckgo:' + review, 'local:16']);
    render({ active: null, nav: { ...pending, serial: 17 } });
    expect(el('#outside').hidden).toBe(true);
    expect(el('#moreWays').hidden).toBe(true);
    click('#outside');
    expect(sent).toEqual(['visit:duckduckgo:' + review, 'local:16']);
  });

  it('offers no external fallback when isolation is unavailable or this tab is private', () => {
    const { el, sent, render, nav, click, reader } = setup();
    const pending = { ...nav, external: true, message: 'No safe public HTTPS address is available.' };
    render({ active: null, nav: pending });
    expect(el('#review').hidden).toBe(true);
    expect(el('#message').textContent).toBe(pending.message);
    expect(el('#outside').hidden).toBe(true);
    click('#outside');
    expect(el('#local').hidden).toBe(true);
    click('#local');
    render({ active: null, nav: { ...pending, local: true }, readers: [{ ...reader, private: true }] });
    expect(el('#local').hidden).toBe(true);
    expect(el('#localMode').hidden).toBe(true);
    expect(el('#writingButton').hidden).toBe(true);
    expect(el('.tab.active').textContent).toContain('Private');
    click('#local');
    click('#outside');
    expect(sent).toEqual([]);
  });

  it('shows the trusted local origin and opens another session by tab ID, never by page text', () => {
    const { dom, el, sent, render, nav, click, reader, address, key, action } = setup();
    const origin = 'http://127.0.0.1:8000';
    const local = { ...reader, local: true, origin, title: 'Session 1' };
    const state = { readers: [local], nav: { ...nav, current: origin, back: true, forward: true } };
    render(state);
    expect(address.value).toBe(origin);
    expect(el('#siteInfo').classList.contains('unsafe')).toBe(true);
    expect(el('#siteInfo').hidden).toBe(false);
    expect(el('#addressIcon').hasAttribute('hidden')).toBe(true);
    for (const name of ['back', 'forward', 'reload']) expect(el('#' + name).hasAttribute('disabled')).toBe(true);
    key('r');
    expect(el('#siteInfo').textContent).toContain('Not secure');
    expect(el('.tab.active').textContent).toContain('Session 1');
    expect(el('#bookmark').hidden).toBe(true);
    expect(el('#external').hidden).toBe(true);
    expect(el('#writingButton').hidden).toBe(true);
    expect(el('#another').hidden).toBe(false);
    key('d');
    expect(sent).toEqual([]);
    click('#another');
    expect(sent).toEqual(['duplicate-tab:47']);
    render({
      resources: true,
      readers: [
        { ...local, current: false },
        { ...reader, id: '52' },
      ],
    });
    expect(el('#list').textContent).toContain(origin);
    expect(el('#list').textContent).toContain('Temporary');
    expect(el('#list').textContent).toContain('protected');
    expect(dom.document.querySelector('#list ' + action('unload-tab:47'))).toBeNull();
    expect(dom.document.querySelector('#list ' + action('keep-tab:47'))).toBeNull();
    const duplicate = '#list ' + action('duplicate-tab:47');
    expect(el(duplicate).getAttribute('aria-label')).toContain('Open another session');
    click(duplicate);
    render();
    expect(el('#another').hidden).toBe(true);
    expect(el('#addressIcon').hasAttribute('hidden')).toBe(true);
    expect(el('#siteInfo').hidden).toBe(false);
    expect(el('#siteInfo').classList.contains('unsafe')).toBe(false);
    expect(el('#domain strong').textContent).toBe('example.org');
    expect(el('#bookmark').hidden).toBe(false);
    expect(el('#writingButton').hidden).toBe(false);
    click('#another');
    expect(sent).toEqual(['duplicate-tab:47', 'duplicate-tab:47']);
  });

  it('keeps private browsing out of writing, bookmarking, history and reopen actions', () => {
    const { render, reader, el, key, sent } = setup();
    render({ readers: [{ ...reader, private: true }], canReopen: true });
    expect(el('#bookmark').hidden).toBe(true);
    expect(el('#libraryButton').hidden).toBe(true);
    expect(el('#writingButton').hidden).toBe(true);
    expect(el('.tab.active').textContent).toContain('Private');
    key('d');
    key('h');
    key('t', true, true);
    expect(sent).toEqual([]);
  });

  it('dismisses the rewrite preview and ignores late replies while keeping a normal draft intact', () => {
    const { dom, render, click, el, nav, sent, reader } = setup();
    const blank = { active: null, nav: { ...nav, current: null }, readers: [{ ...reader, blank: true, loaded: false }] };
    render(blank);
    click('#writingButton');
    const draft = el('#draft') as HTMLTextAreaElement;
    draft.value = 'First line. Keep this line.';
    draft.setSelectionRange(0, 11);
    click('#reviewDraft');
    click('#generate');
    expect(sent[0]).toContain('First line.');
    expect(sent[0]).not.toContain('Keep this line.');
    render({ ...blank, readers: [{ ...blank.readers[0], id: '53', private: true }] });
    dom.rewriteResult({ text: 'Late reply', error: '' });
    expect(el('#scratch').hidden).toBe(true);
    expect(el('#rewritePopup').hasAttribute('open')).toBe(false);
    expect((el('#originalText') as HTMLTextAreaElement).value).toBe('');
    expect((el('#suggestion') as HTMLTextAreaElement).value).toBe('');
    expect(el('#home').hidden).toBe(true);
    expect(el('#privateHome').hidden).toBe(false);
    render(blank);
    expect(el('#scratch').hidden).toBe(true);
    click('#writingButton');
    expect(draft.value).toBe('First line. Keep this line.');
  });

  it('scopes zoom to visible web pages and keyboard navigation to open tabs', () => {
    const { render, el, key, sent } = setup();
    render({ zoom: 130 });
    expect(el('#scale').textContent).toBe('130%');
    key('+', true, true);
    key('-');
    key('0');
    render({ zoom: 300 });
    key('+', true, true);
    render({ zoom: 50 });
    key('-');
    render({ resources: true });
    key('0');
    key('Tab');
    key('Tab', true, true);
    key('1');
    key('9');
    expect(sent).toEqual([
      'zoom-in',
      'zoom-out',
      'zoom-reset',
      'select-tab:52',
      'select-tab:52',
      'select-tab:47',
      'select-tab:52',
    ]);
  });

  it('keeps sample sessions available alongside a blank tab and preserves guide protection', () => {
    const { render, reader, el, click, key, sent, action } = setup();
    const state = {
      active: 'Admin',
      examples: true,
      loaded: ['Admin', 'Guide'],
      readers: [{ ...reader, blank: true, loaded: false, current: false }],
      resources: true,
      protected: true,
      eligible: false,
    };
    render(state);
    expect(el('#summary').textContent).toContain('2 loaded');
    expect(el(action('Admin')).getAttribute('aria-selected')).toBe('true');
    expect(el('#unload').hasAttribute('disabled')).toBe(true);
    click(action('protect'));
    render({ ...state, protected: false, eligible: true });
    click('#unload');
    key('Escape', false);
    key('w');
    expect(sent).toEqual(['protect', 'unload', 'resources', 'close-Admin']);
  });

  it('offers safe older bookmarks for review without offering to rewrite the list', () => {
    const { render, library, el, action, key, sent } = setup();
    render({ libraryOpen: true, library: { ...library, readOnly: true } });
    expect(el('#libraryStatus').textContent).toContain('read-only');
    expect(el(action('visit-bookmark:25')).textContent).toContain('example.net');
    expect(el(action('forget-bookmark:25'))).toBeNull();
    expect(el('#bookmark').hidden).toBe(true);
    key('d');
    expect(sent).toEqual([]);
  });

  it('filters locally and asks before clearing history', () => {
    const { dom, render, library, click, el, key, sent, action } = setup();
    render({
      libraryOpen: true,
      library: { ...library, recording: true, history: [{ id: '18', url: 'https://example.org/faq' }] },
    });
    const filter = el('#filter') as HTMLInputElement;
    filter.value = 'faq';
    filter.dispatchEvent(new dom.Event('input'));
    expect(el('#bookmarks').textContent).toContain('No matching');
    expect(el(action('visit-history:18')).textContent).toContain('faq');
    click('#clear');
    key('Escape', false);
    expect(el('#clearReview').hidden).toBe(true);
    expect(sent).toEqual([]);
    click('#clear');
    click(action('clear-history'));
    click(action('history-off'));
    expect(sent).toEqual(['clear-history', 'history-off']);
  });

  it('protects kept, pinned and split tabs from both manual unload actions', () => {
    const { render, reader, el, action, sent, dom } = setup();
    const background = { ...reader, current: false, canSuspend: true };
    const readers = [
      reader,
      { ...background, id: '1', keep: true },
      { ...background, id: '2', pinned: true },
      { ...background, id: '3', split: true },
    ];
    render({ resources: true, readers });
    for (const id of ['1', '2', '3']) {
      expect(dom.document.querySelector(action('suspend-tab:' + id))).toBeNull();
      const unload = el(action('unload-tab:' + id));
      expect(unload.hasAttribute('disabled')).toBe(true);
      unload.click();
    }
    expect(sent).toEqual([]);
    expect(el('#list ' + action('select-tab:2')).textContent).toContain('Pinned');
    expect(el(action('keep-tab:1')).getAttribute('aria-pressed')).toBe('true');
    expect(el('#unloadHelp').textContent).toContain('Keep active');
    expect(el('#unloadHelp').textContent).toContain('reload');
  });

  it('keeps focus on the same tab in Resources after unloading it', () => {
    const { dom, render, readers, action, el, sent } = setup();
    render({ resources: true, readers });
    const unload = el(action('unload-tab:52'));
    unload.focus();
    unload.click();
    expect(sent).toEqual(['unload-tab:52']);
    render({ resources: true, readers: [readers[0], { ...readers[1], loaded: false, eligible: false }] });
    expect(dom.document.activeElement).toBe(el('#list ' + action('select-tab:52')));
  });

  it('only offers unloading a loaded, unprotected background page', () => {
    const { render, reader, readers, el, action, click, sent, dom } = setup();
    render({
      resources: true,
      readers: [
        ...readers,
        { ...reader, id: '90', current: false, keep: true },
        { ...reader, id: '91', current: false, private: true },
        { ...reader, id: '92', current: false, eligible: false },
        { ...reader, id: '99', current: false, loaded: false },
      ],
    });
    const unloads = Array.from(dom.document.querySelectorAll('#list [data-action^="unload-tab:"]'));
    expect(
      unloads.filter((button) => !button.hasAttribute('disabled')).map((button) => button.getAttribute('data-action')),
    ).toEqual(['unload-tab:52']);
    expect(el('#summary').textContent).toContain('5 loaded');
    expect(el('#summary').textContent).toContain('1 unloaded');
    for (const command of ['unload-tab:52', 'pin-tab:52', 'left-tab:52', 'keep-tab:47', 'duplicate-tab:47'])
      click('#list ' + action(command));
    expect(sent).toEqual(['unload-tab:52', 'pin-tab:52', 'left-tab:52', 'keep-tab:47', 'duplicate-tab:47']);
  });

  it('passes opaque identifiers for library actions, with no background requests', () => {
    const { render, library, el, click, action, sent, dom } = setup();
    click('#bookmark');
    click('#libraryButton');
    const url = 'https://example.org/<img src=x>';
    render({ libraryOpen: true, library: { ...library, bookmarks: [{ id: '12', url }] } });
    expect(el(action('visit-bookmark:12')).textContent).toContain(url);
    expect(dom.document.querySelector('#library img')).toBeNull();
    click(action('visit-bookmark:12'));
    click(action('forget-bookmark:12'));
    click(action('history-on'));
    expect(sent).toEqual(['bookmark', 'library', 'visit-bookmark:12', 'forget-bookmark:12', 'history-on']);
    render();
    expect(el('#library').textContent).not.toContain(url);
  });

  it('leaves a changed destination unapproved and never submits a partial paste', () => {
    const { render, nav, dom, address, sent, click, key, el } = setup();
    render({ active: null, nav: { ...nav, review: 'https://example.org/', serial: 41 } });
    address.value = 'example.net';
    address.dispatchEvent(new dom.Event('input'));
    expect(el('#read').hasAttribute('disabled')).toBe(true);
    click('#read');
    expect(sent).toEqual([]);
    key('Enter', false);
    expect(sent).toEqual(['visit:duckduckgo:example.net']);
    render({ active: null, nav: { ...nav, review: 'https://example.net/', serial: 42 } });
    click('#read');
    expect(sent.at(-1)).toBe('read:42');
    const paste = new dom.Event('paste', { cancelable: true });
    Object.assign(paste, { clipboardData: { getData: () => 'first line\napi key' } });
    address.dispatchEvent(paste);
    expect(paste.defaultPrevented).toBe(true);
    expect(address.value).toContain('first line api key');
  });

  it('answers the question of a page once, and never with words that the person did not confirm', () => {
    const { dom, el, sent, render, reader, click, press } = setup();
    const live = { ...reader, live: true, origin: 'https://example.org' };
    render({ readers: [live] });
    dom.askPage({ tab: reader.id, id: '1', site: 'example.org', kind: 'prompt', text: '<b>Name?</b>', preset: 'Ada' });
    dom.askPage({ tab: reader.id, id: '2', site: 'maps.example.org', kind: 'location', text: '', preset: '' });
    expect(el('#askText').textContent).toBe('<b>Name?</b>');
    click('#askYes');
    expect(el('#askTitle').textContent).toBe('maps.example.org wants to know your location');
    expect(dom.document.activeElement === el('#askNo')).toBe(true);
    press('Escape');
    const answers = ['answer:' + reader.id + ':1:text:Ada', 'answer:' + reader.id + ':2:no'];
    const answered = () => sent.filter((command) => command.startsWith('answer:'));
    expect(answered()).toEqual(answers);
    dom.askPage({ tab: reader.id, id: '3', site: 'example.org', kind: 'password', text: 'Staff', preset: '' });
    (el('#askValue') as HTMLInputElement).value = 'not sent';
    render({
      readers: [
        { ...live, current: false },
        { ...reader, id: '52' },
      ],
    });
    expect(el('#askBar').hidden).toBe(true);
    expect(answered()).toEqual(answers);
    dom.askPage({ tab: '52', id: '4', site: 'example.org', kind: 'password', text: 'Staff', preset: '' });
    expect((el('#askValue') as HTMLInputElement).value).toBe('');
  });
});

describe('Browser chrome Slice 1 theme, a11y, fixture gating, and streamlined review', () => {
  it('syncs QuireHut data-theme tokens including light, dark, contrast, and system fallback', () => {
    const { dom, render } = setup();
    expect(dom.document.documentElement.dataset.theme).toBe('system');
    render({ theme: 'dark', motion: 'reduced' });
    expect(dom.document.documentElement.dataset.theme).toBe('dark');
    expect(dom.document.documentElement.dataset.motion).toBe('reduced');
    render({ theme: 'contrast', motion: 'system' });
    expect(dom.document.documentElement.dataset.theme).toBe('contrast');
    expect(dom.document.documentElement.dataset.motion).toBe('system');
    render({ theme: 'light' });
    expect(dom.document.documentElement.dataset.theme).toBe('light');
    render({ theme: 'invalid-theme' });
    expect(dom.document.documentElement.dataset.theme).toBe('system');
  });

  it('uses ARIA tablist/tab with roving tabindex, arrow-key navigation, and visible Unloaded badge', () => {
    const { dom, el, render, reader } = setup();
    const asleepTab = { ...reader, id: '60', current: false, loaded: false, title: 'archived.example' };
    render({ readers: [reader, { ...reader, id: '52', current: false, title: 'example.net' }, asleepTab] });
    const tablist = el('#tabs');
    expect(tablist.getAttribute('role')).toBe('tablist');
    const tabButtons = Array.from(tablist.querySelectorAll<HTMLElement>('[role="tab"]'));
    expect(tabButtons).toHaveLength(3);
    const [first, second, third] = tabButtons as [HTMLElement, HTMLElement, HTMLElement];
    expect(el('#browserPanel').getAttribute('role')).toBe('tabpanel');
    expect(first.getAttribute('aria-selected')).toBe('true');
    expect(first.getAttribute('aria-controls')).toBe('browserPanel');
    expect(first.getAttribute('tabindex')).toBe('0');
    expect(second.getAttribute('aria-selected')).toBe('false');
    expect(second.getAttribute('tabindex')).toBe('-1');
    expect(third.querySelector('.badge')?.textContent).toBe('Unloaded');

    first.focus();
    first.dispatchEvent(new dom.KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true, cancelable: true }));
    expect(dom.document.activeElement).toBe(second);
    expect(second.getAttribute('tabindex')).toBe('0');
    expect(first.getAttribute('tabindex')).toBe('-1');

    second.dispatchEvent(new dom.KeyboardEvent('keydown', { key: 'End', bubbles: true, cancelable: true }));
    expect(dom.document.activeElement).toBe(third);

    third.dispatchEvent(new dom.KeyboardEvent('keydown', { key: 'Home', bubbles: true, cancelable: true }));
    expect(dom.document.activeElement).toBe(first);

    first.dispatchEvent(new dom.KeyboardEvent('keydown', { key: 'ArrowLeft', bubbles: true, cancelable: true }));
    expect(dom.document.activeElement).toBe(third);

    // When no tab is currently selected, first tab still receives tabindex="0" fallback
    render({
      active: null,
      readers: [
        { ...reader, id: '47', current: false },
        { ...reader, id: '52', current: false, title: 'example.net' },
      ],
    });
    const unselectedTabs = Array.from(tablist.querySelectorAll<HTMLElement>('[role="tab"]'));
    expect(unselectedTabs[0]?.getAttribute('tabindex')).toBe('0');
    expect(unselectedTabs[1]?.getAttribute('tabindex')).toBe('-1');
  });

  it('keeps tab nodes and keyboard focus through loading changes, reordering and background redirects', () => {
    const { dom, el, render, reader, nav, press, sent } = setup();
    const readers = Array.from({ length: 100 }, (_, i) => ({ ...reader, live: true, current: i === 0, id: String(i + 1) }));
    render({ readers });
    const first = el('#tabs .label');
    first.focus();
    press('End');
    const last = el('#tabs .tab:last-child .label');
    dom.updateTab({ id: '100', origin: 'https://redirect.example.org' });
    expect(last.textContent).toContain('redirect.example.org');
    expect(dom.document.activeElement === last).toBe(true);
    expect(last.getAttribute('tabindex')).toBe('0');
    expect(el('#tabs .label') === first).toBe(true);
    for (const loading of [true, false]) {
      dom.updatePage({ id: '1', nav: { ...nav, loading }, saved: false });
      expect(first.getAttribute('aria-busy')).toBe(String(loading));
      expect(first.closest('.tab')?.classList.contains('loading')).toBe(loading);
    }
    render({ readers: [...readers].reverse() });
    expect(el('#tabs .label') === last).toBe(true);
    expect(dom.document.activeElement === last).toBe(true);
    expect(el('#tabs').querySelector('img, [href^="http"]')).toBeNull();
    expect(sent).toEqual([]);
  });

  it('opens tab actions from the keyboard without activating a background tab and dismisses them on Escape', () => {
    const { el, dom, press, action, sent } = setup();
    const tab = el('#tabs ' + action('select-tab:52'));
    tab.focus();
    expect(press('F10', true)).toBe(false);
    const menu = el('#tabMenu');
    expect(menu.getAttribute('role')).toBe('menu');
    const items = menu.querySelectorAll('[role="menuitem"]');
    expect(dom.document.activeElement === items[0]).toBe(true);
    press('ArrowUp');
    expect(dom.document.activeElement === items[items.length - 1]).toBe(true);
    press('ArrowDown');
    expect(dom.document.activeElement === items[0]).toBe(true);
    press('Escape');
    expect(menu.classList.contains('open')).toBe(false);
    expect(dom.document.activeElement === tab).toBe(true);
    expect(sent).toEqual([]);
    press('ContextMenu');
    el('#tabMenu ' + action('pin-tab:52')).click();
    expect(menu.classList.contains('open')).toBe(false);
    expect(sent).toEqual(['pin-tab:52']);
    press('Delete');
    expect(sent.at(-1)).toBe('close-tab:52');
    tab.dispatchEvent(new dom.MouseEvent('auxclick', { button: 1, bubbles: true }));
    expect(sent).toEqual(['pin-tab:52', 'close-tab:52', 'close-tab:52']);
  });

  it('offers only compatible tab actions, keeping private and protected sessions out of the menu', () => {
    const { render, reader, el, action, tabMenu, sent } = setup();
    const live = { ...reader, live: true, muted: true };
    const hidden = { ...live, id: '2', current: false, private: true, origin: 'https://secret.example.org', label: 'Secret' };
    const pinned = { ...reader, id: '3', current: false, pinned: true, canSuspend: true };
    render({ readers: [pinned, live, hidden], canReopen: true });
    expect(el('#tabs').outerHTML).not.toContain('secret.example.org');
    const menu = tabMenu('2');
    for (const command of ['duplicate-tab:2', 'mute-tab:2', 'split-tab:2', 'bookmark', 'reopen']) {
      expect(menu.querySelector(action(command))).toBeNull();
    }
    expect(menu.textContent).not.toContain('Secret');
    tabMenu('3');
    expect(menu.querySelector(action('suspend-tab:3'))).toBeNull();
    expect(menu.querySelector(action('right-tab:3'))).toBeNull();
    expect(menu.querySelector(action('pin-tab:3'))?.textContent).toContain('Unpin');
    el('#tabMenu ' + action('split-tab:3')).click();
    tabMenu('47');
    expect(menu.querySelector(action('keep-tab:47'))).toBeNull();
    expect(menu.querySelector(action('mute-tab:47'))?.textContent).toContain('Unmute');
    el('#tabMenu ' + action('mute-tab:47')).click();
    tabMenu('47');
    el('#tabMenu ' + action('bookmark')).click();
    tabMenu('47');
    el('#tabMenu ' + action('reopen')).click();
    tabMenu('47');
    render({ readers: [{ ...reader, private: true }] });
    expect(menu.classList.contains('open')).toBe(false);
    expect(tabMenu('47').querySelector(action('bookmark'))).toBeNull();
    expect(sent).toEqual(['split-tab:3', 'mute-tab:47', 'bookmark', 'reopen']);
  });

  it('only groups closes of unprotected background tabs that need no session or download prompt', () => {
    const { reader, render, sent, tabMenu, el } = setup();
    const background = { ...reader, id: '1', current: false };
    const readers = [{ ...background, pinned: true, id: '3' }, background, reader, { ...background, id: '2' }];
    render({ readers });
    tabMenu('47');
    el('#tabMenu [aria-label="Close tabs to the right"]').click();
    expect(sent).toEqual(['close-tab:2']);
    tabMenu('47');
    el('#tabMenu [aria-label="Close other tabs"]').click();
    expect(sent).toEqual(['close-tab:2', 'close-tab:1', 'close-tab:2']);
    for (const flag of ['live', 'local', 'private', 'keep', 'split', 'download']) {
      render({ readers: [...readers, { ...background, id: '4', [flag]: true }] });
      const menu = tabMenu('47');
      expect(menu.textContent).not.toContain('Close other tabs');
      expect(menu.textContent).not.toContain('Close tabs to the right');
    }
  });

  it('scrolls an overflowing strip without changing selection or taking focus from the address', () => {
    const { dom, sent, el, address, render, readers } = setup();
    const strip = el('#tabs');
    address.focus();
    Object.defineProperties(strip, {
      scrollWidth: { value: 400 },
      clientWidth: { value: 200 },
      getBoundingClientRect: { value: () => ({ left: 40, right: 240 }) },
    });
    Object.defineProperty(el('#tabs .tab:last-child'), 'getBoundingClientRect', { value: () => ({ left: 180, right: 320 }) });
    render({ readers: readers.map((tab) => ({ ...tab, current: !tab.current })) });
    expect(strip.scrollLeft).toBe(80);
    strip.dispatchEvent(new dom.WheelEvent('wheel', { deltaY: -20, cancelable: true }));
    expect(strip.scrollLeft).toBe(60);
    strip.dispatchEvent(Object.assign(new dom.WheelEvent('wheel', { deltaY: -20, cancelable: true }), { ctrlKey: true }));
    expect(strip.scrollLeft).toBe(60);
    expect(dom.document.activeElement === address).toBe(true);
    expect(sent).toEqual([]);
  });

  it('keeps the hundredth tab visible when split badges or Find leave less space', () => {
    const observed = new Map<HTMLElement, () => void>();
    const { dom, el, reader, render, click } = setup(undefined, observed);
    const readers = Array.from({ length: 100 }, (_, i) => ({ ...reader, live: true, current: i === 99, id: String(i + 1) }));
    render({ readers });
    const strip = el('#tabs');
    const active = el('#tabs .tab:last-child');
    expect(active.classList.contains('active')).toBe(true);
    let width = 480;
    let end = 11000;
    Object.defineProperties(strip, {
      scrollWidth: { get: () => end },
      clientWidth: { get: () => width },
      getBoundingClientRect: { value: () => ({ left: 0, right: width }) },
    });
    Object.defineProperty(active, 'getBoundingClientRect', {
      value: () => ({ left: end - 110 - strip.scrollLeft, right: end - strip.scrollLeft }),
    });
    strip.scrollLeft = end - width;
    end += 47;
    render({ readers: readers.map((tab, i) => ({ ...tab, split: i === 0 })) });
    expect(strip.scrollLeft).toBe(end - width);
    click('#findButton');
    width = 220;
    observed.get(strip)?.();
    expect(strip.scrollLeft).toBe(end - width);
    expect(dom.document.activeElement === el('#findText')).toBe(true);
  });

  it('reorders by native tab ID only within one pinned group and never activates the dragged tab', () => {
    const { dom, el, render, reader, action, sent } = setup();
    render({
      readers: [{ ...reader, id: '1', pinned: true }, ...['2', '3', '4'].map((id) => ({ ...reader, id, current: false }))],
    });
    const source = el('#tabs ' + action('select-tab:2'));
    const drag = (id: string) => {
      const target = el('#tabs ' + action('select-tab:' + id));
      Object.defineProperty(dom.document, 'elementFromPoint', { configurable: true, value: () => target });
      for (const type of ['pointerdown', 'pointermove', 'pointerup']) {
        source.dispatchEvent(
          new dom.PointerEvent(type, { pointerId: 1, bubbles: true, button: 0, clientX: type === 'pointerdown' ? 0 : 100 }),
        );
      }
      source.dispatchEvent(new dom.MouseEvent('click', { bubbles: true, detail: 1 }));
    };
    drag('1');
    expect(sent).toEqual([]);
    drag('4');
    expect(sent).toEqual(['right-tab:2', 'right-tab:2']);
    expect(el('#tabs .tab:nth-child(2) .label') === source).toBe(true);
  });

  it('hides fixture-only Unload guide button and disables Alt+U outside fixture builds', () => {
    const { dom, el, sent, render } = setup();
    render({ examples: false, resources: true, eligible: true, loaded: ['Guide'] });
    expect(el('#unload').hidden).toBe(true);
    expect(el('#unload').hasAttribute('aria-keyshortcuts')).toBe(false);
    dom.document.dispatchEvent(new dom.KeyboardEvent('keydown', { key: 'u', altKey: true, bubbles: true, cancelable: true }));
    expect(sent).toEqual([]);
  });

  it('streamlines #review with one primary action, collapsed More ways to open, and on-demand details', () => {
    const { el, nav, render } = setup();
    render({
      active: null,
      nav: { ...nav, review: 'https://example.org/docs', interactive: true, canHandoff: true, serial: 5 },
    });
    expect(el('#review').hidden).toBe(false);
    expect(el('#reviewSummary').textContent).toContain('Browse runs scripts');
    expect((el('#reviewDetails') as unknown as { open: boolean }).open).toBe(false);
    expect((el('#moreWays') as unknown as { open: boolean }).open).toBe(false);
    expect(el('#moreWays').hidden).toBe(false);
    expect(el('#primaryActions').querySelectorAll('button:not([hidden]):not([data-action="cancel"])')).toHaveLength(1);
    expect(el('#primaryActions').contains(el('#browse'))).toBe(true);
    expect(el('#secondaryActions').contains(el('#read'))).toBe(true);
    expect(el('#secondaryActions').contains(el('#outside'))).toBe(true);

    render({
      active: null,
      nav: { ...nav, review: 'https://example.org/docs', handoff: true, canHandoff: true, external: true, serial: 6 },
    });
    expect(el('#primaryActions').contains(el('#outside'))).toBe(true);
    expect(el('#moreWays').hidden).toBe(true);
  });

  it('defaults to not sending a sensitive search and requires a new review before opening it', () => {
    const { dom, el, click, nav, render, sent, address } = setup();
    const review = 'https://example.org/search?q=sample%3Dfictional';
    const search = { ...nav, review, interactive: true, reuse: true, canHandoff: true, sensitiveSearch: true, serial: 31 };
    render({ active: null, nav: search });
    expect(el('#destination').textContent).toBe(review);
    expect(el('#question').textContent).toContain('secret');
    expect(el('#reviewSummary').textContent).toContain('search engine');
    expect(dom.document.activeElement).toBe(el('#cancelReview'));
    expect(el('#cancelReview').textContent).toBe("Don't send");
    expect(el('#search-review').textContent).toBe('Review search');
    for (const id of ['read', 'browse', 'fresh', 'local', 'outside']) {
      expect(el('#' + id).hidden).toBe(true);
      click('#' + id);
    }
    expect(el('#moreWays').hidden).toBe(true);
    expect(sent).toEqual([]);
    click('#cancelReview');
    expect(sent).toEqual(['cancel']);
    render({ active: null, nav: { ...search, serial: 32 } });
    address.value = 'edited';
    address.dispatchEvent(new dom.Event('input'));
    click('#search-review');
    expect(sent).toEqual(['cancel']);
    render({ active: null, nav: { ...search, serial: 33 } });
    click('#search-review');
    click('#search-review');
    render({ active: null, nav: { ...search, sensitiveSearch: false, serial: 34 } });
    expect(el('#search-review').hidden).toBe(true);
    expect(el('#cancelReview').textContent).toBe('Cancel');
    expect(dom.document.activeElement).toBe(el('#question'));
    expect(sent).toEqual(['cancel', 'search-review:33']);
    click('#read');
    expect(sent).toEqual(['cancel', 'search-review:33', 'read:34']);
  });

  it('requires a new approval of the exact address after requesting a default browser review', () => {
    const { dom, el, address, nav, render, sent, click } = setup();
    const original = { ...nav, review: 'https://example.org/guide?topic=sample', serial: 7 };
    render({ active: null, nav: original });
    expect(el('#outside').hidden).toBe(true);
    expect(el('#moreWays').hidden).toBe(true);
    click('#outside');
    expect(sent).toEqual([]);
    render({ active: null, nav: { ...original, canHandoff: true } });
    expect(el('#outside').hidden).toBe(false);
    expect(el('#outside').textContent).toBe('Review in default browser…');
    click('#outside');
    click('#outside');
    const review = 'https://example.org/guide';
    const approved = { ...nav, canHandoff: true, handoff: true, external: true, shortened: true, review, serial: 8 };
    render({ active: null, nav: approved });
    expect(dom.document.activeElement).toBe(el('#question'));
    expect(el('#destination').textContent).toBe(review);
    expect(address.value).toBe(review);
    expect(el('#reviewSummary').textContent).toContain('shortened');
    expect(el('#outside').textContent).toBe('Open in default browser');
    expect(el('#read').hidden).toBe(true);
    expect(sent).toEqual(['outside:7']);
    click('#outside');
    click('#outside');
    expect(sent).toEqual(['outside:7', 'outside:8']);
    render({ active: null, nav: { ...approved, serial: 9 } });
    address.value = original.review;
    address.dispatchEvent(new dom.Event('input'));
    click('#outside');
    expect(sent).toEqual(['outside:7', 'outside:8']);
  });

  it('requests review for the current tab and only offers the previous site’s home page for sign-in', () => {
    const { dom, el, reader, nav, render, sent, click } = setup();
    click('#external');
    const readers = [{ ...reader, live: true, id: '51' }];
    const sitePrefs = { currentHost: 'accounts.example.org', handoffReason: 'Sign in in your default browser.' };
    render({ readers, nav, sitePrefs });
    expect(el('#external').hidden).toBe(false);
    expect(el('#handoffBar').hidden).toBe(false);
    click('#handoffOpen');
    const review = 'https://previous.example.org/';
    render({
      active: null,
      readers,
      sitePrefs,
      nav: { ...nav, review, serial: 22, external: true, handoff: true, canHandoff: true, signIn: true, shortened: true },
    });
    expect(el('#handoffBar').hidden).toBe(true);
    expect(el('#destination').textContent).toBe(review);
    expect(el('#reviewSummary').textContent).toContain('previous site’s home page');
    click('#handoffOpen');
    click('#external');
    expect(sent).toEqual(['external:47', 'external:51']);
    click('#outside');
    expect(sent.at(-1)).toBe('outside:22');
    render({ readers });
    dom.updatePage({ id: '51', nav, sitePrefs, saved: false });
    expect(el('#handoffBar').hidden).toBe(false);
    dom.updatePage({ id: '51', nav, sitePrefs: { currentHost: 'example.org' }, saved: false });
    expect(el('#handoffBar').hidden).toBe(true);
  });

  it('reserves Mod+K for the main app, uses Mod+L for address focus, and exposes toolbar shortcut hints', () => {
    const { dom, el, address } = setup();
    const resourcesBtn = el('#resources');
    resourcesBtn.focus();
    const kEvent = new dom.KeyboardEvent('keydown', { key: 'k', ctrlKey: true, bubbles: true, cancelable: true });
    resourcesBtn.dispatchEvent(kEvent);
    expect(kEvent.defaultPrevented).toBe(false);
    expect(dom.document.activeElement).toBe(resourcesBtn);

    const lEvent = new dom.KeyboardEvent('keydown', { key: 'l', ctrlKey: true, bubbles: true, cancelable: true });
    resourcesBtn.dispatchEvent(lEvent);
    expect(lEvent.defaultPrevented).toBe(true);
    expect(dom.document.activeElement).toBe(address);

    expect(el('[data-action="new"]').title).toMatch(/\((?:Ctrl\+|⌘)T\)/);
    expect(el('#libraryButton').title).toMatch(/\((?:Ctrl\+|⌘)H\)/);
    expect(el('#resources').title).toMatch(/\((?:Ctrl\+Shift\+|⌘⇧)A\)/);
    expect(address.getAttribute('aria-keyshortcuts')).toBe('Control+L');
  });

  it('acts on keys the window passes on, undoes in the focused field, and leaves an open dialog alone', () => {
    const { dom, el, sent, address, render } = setup();
    render();
    const edits: string[] = [];
    Object.assign(dom.document, { execCommand: (command: string) => edits.push(command) });
    el('#resources').focus();
    dom.pressKey('l', false);
    expect(dom.document.activeElement).toBe(address);
    dom.pressKey('p', true);
    dom.pressKey('w', false);
    expect(sent.slice(-2)).toEqual(['new-private', 'close-tab:47']);
    dom.pressKey('z', false);
    dom.pressKey('z', true);
    expect(edits).toEqual(['undo', 'redo']);

    const before = sent.length;
    el('#closeDraft').setAttribute('open', '');
    dom.pressKey('w', false);
    expect(sent.length).toBe(before);
  });

  it('sends the article once, offers Retry after a timeout and shows the acknowledged revision', () => {
    const { dom, el, click, render, readers, sent, address } = setup();
    const article = { active: 'Web', resources: false, readers, studioSource: '47:3' };
    const button = el('#sendStudio') as unknown as HTMLButtonElement;
    render(article);
    click('#moreTools');
    button.focus();
    expect(button.textContent).toBe('Send to Markdown Studio');
    button.click();
    button.click();
    expect(sent).toEqual(['send-studio:47:3']);
    expect(dom.document.activeElement).toBe(el('#moreTools'));
    expect(button.disabled).toBe(true);
    expect(button.dataset.action).toBeUndefined();
    expect(el('#studioStatus').textContent).toContain('Sending');
    render({ ...article, studioState: 'pending', studioNotice: 'Check Markdown Studio for your text.' });
    expect(button.textContent).toContain('Sending');
    button.click();
    dom.updateResources({ ...article, studioState: 'retry' });
    expect(el('#studioStatus').textContent).toContain('Retry');
    expect(button.textContent).toContain('Retry');
    button.click();
    button.click();
    expect(sent).toEqual(['send-studio:47:3', 'send-studio:47:3']);
    dom.updateResources({ ...article, studioState: 'pending' });
    address.focus();
    address.value = 'বাংলা 日本語';
    address.setSelectionRange(1, 4);
    dom.updateResources({ ...article, studioState: 'opened' });
    expect(el('#studioStatus').textContent).toContain('Save your document before closing.');
    expect(dom.document.activeElement).toBe(address);
    expect(address.value).toBe('বাংলা 日本語');
    expect(address.selectionEnd).toBe(4);
    expect(button.textContent).toBe('Show in Markdown Studio');
    click('#moreTools');
    button.focus();
    dom.updateResources({ ...article, studioState: 'durable' });
    expect(dom.document.activeElement).toBe(button);
    expect(el('#studioStatus').textContent).toContain('A recovery copy is available.');
    dom.updateResources({ ...article, studioState: 'opened' });
    expect(el('#studioStatus').textContent).not.toContain('A recovery copy is available.');
    expect(button.textContent).toBe('Show in Markdown Studio');
    button.click();
    button.click();
    expect(sent.filter((message) => message.startsWith('show-studio:'))).toHaveLength(1);
    expect(sent.at(-1)).toBe('show-studio:47:3');
    expect(dom.document.activeElement).toBe(el('#moreTools'));
    dom.updateResources({ ...article, studioState: 'closed' });
    expect(button.hidden).toBe(true);
    expect(button.dataset.action).toBeUndefined();
    expect(el('#studioStatus').textContent).toContain('Reload');
    render({ ...article, studioSource: '47:4' });
    dom.updateResources({ ...article, studioState: 'durable' });
    expect(button.dataset.action).toBe('send-studio:47:4');
    expect(el('#studioStatus').hidden).toBe(true);
  });

  it('pauses Reader while the previous article is sending without consuming the next review', () => {
    const { dom, nav, readers, render, click, el, sent, address } = setup();
    const review = { active: null, resources: false, readers, nav: { ...nav, review: 'https://example.org/next' } };
    render({ ...review, studioState: 'pending' });
    expect(el('#sendStudio').hidden).toBe(true);
    click('#read');
    expect(sent).toEqual([]);
    expect(el('#message').textContent).toContain('Waiting for Markdown Studio');
    dom.updateResources({ ...review, studioState: null });
    expect(el('#message').textContent).not.toContain('Waiting for Markdown Studio');
    click('#read');
    expect(sent).toEqual(['read:1']);
    render({ ...review, nav: { ...review.nav, serial: 2 }, studioState: 'pending' });
    address.value = 'example.net';
    address.dispatchEvent(new dom.Event('input'));
    dom.updateResources({ ...review, studioState: null });
    click('#read');
    expect(sent).toEqual(['read:1']);
    expect(el('#message').textContent).toContain('edited address');
  });

  it('allows a retry from a remembered external review only at the original address', () => {
    const { reader, nav, render, click, el, sent } = setup();
    const review = {
      active: null,
      readers: [{ ...reader, loaded: false, suspended: true }],
      studioSource: '47:3',
      studioState: 'retry',
      nav: { ...nav, review: nav.current, external: true, remembered: true, handoff: true, canHandoff: true },
    };
    render(review);
    expect(el('#read').hidden).toBe(true);
    expect(el('#sendStudio').hidden).toBe(false);
    click('#sendStudio');
    expect(sent).toEqual(['send-studio:47:3']);
    render({ ...review, nav: { ...review.nav, serial: 2, shortened: true } });
    expect(el('#sendStudio').hidden).toBe(true);
  });

  it('retries an unloaded article only during its unchanged address review without opening the site', () => {
    const { dom, reader, nav, render, click, el, address, sent } = setup();
    const article = {
      active: null,
      resources: false,
      readers: [{ ...reader, loaded: false, suspended: true }],
      studioSource: '47:3',
    };
    const review = { ...article, nav: { ...nav, current: null, review: nav.current, interactive: true } };
    render({ ...review, studioState: 'retry' });
    expect(el('#sendStudio').hidden).toBe(false);
    expect(el('#message').textContent).toContain('Retry');
    click('#moreTools');
    click('#sendStudio');
    const read = el('#read') as unknown as HTMLButtonElement;
    expect(read.disabled).toBe(true);
    read.click();
    render({ ...review, studioState: 'pending' });
    expect(dom.document.activeElement).toBe(el('#moreTools'));
    click('#sendStudio');
    dom.updateResources({ ...article, studioState: 'retry' });
    expect(read.disabled).toBe(false);
    expect(el('#sendStudio').dataset.action).toBe('send-studio:47:3');
    dom.updateResources({ ...article, studioState: 'opened' });
    expect(el('#sendStudio').dataset.action).toBe('show-studio:47:3');
    click('#moreTools');
    click('#sendStudio');
    address.focus();
    address.value = 'example.net';
    address.dispatchEvent(new dom.Event('input'));
    dom.updateResources({ ...article, studioState: 'durable' });
    expect(read.disabled).toBe(true);
    expect(el('#sendStudio').hidden).toBe(true);
    expect(el('#message').textContent).toContain('edited address');
    expect(address.value).toBe('example.net');
    click('#sendStudio');
    expect(sent).toEqual(['send-studio:47:3', 'show-studio:47:3']);
  });

  it('withdraws Show on a passive update without leaving focus on the hidden action', () => {
    const { dom, readers, render, click, el, sent } = setup();
    const article = { active: 'Web', resources: false, readers, studioSource: '47:3', studioState: 'durable' };
    render(article);
    click('#moreTools');
    el('#sendStudio').focus();
    expect(el('#sendStudio').dataset.action).toBe('show-studio:47:3');
    dom.updateResources({ ...article, studioSource: null, studioState: null });
    expect(dom.document.activeElement).toBe(el('#moreTools'));
    expect(el('#sendStudio').hidden).toBe(true);
    expect(el('#sendStudio').dataset.action).toBeUndefined();
    dom.updateResources({ ...article, studioState: 'opened' });
    expect(el('#sendStudio').dataset.action).toBe('show-studio:47:3');
    dom.updateResources({ ...article, studioState: 'opened', readers: [{ ...readers[0], private: true }] });
    expect(el('#sendStudio').hidden).toBe(true);
    click('#sendStudio');
    expect(sent).toEqual([]);
  });

  it('drops the article action on private, inactive and superseded pages', () => {
    const { dom, el, render, reader, sent } = setup();
    const source = { studioSource: '47:3', readers: [reader] };
    render(source);
    expect(el('#sendStudio').dataset.action).toBe('send-studio:47:3');
    dom.updateResources({ ...source, active: 'Web', resources: false, studioState: 'opened' });
    expect(el('#studioStatus').textContent).toContain('Opened in Markdown Studio.');
    for (const change of [
      { readers: [{ ...reader, private: true }] },
      { readers: [{ ...reader, live: true }] },
      { readers: [{ ...reader, local: true }] },
      { readers: [{ ...reader, id: '52' }] },
      { active: null },
      { resources: true },
      { libraryOpen: true },
      { studioSource: null },
    ]) {
      render({ ...source, ...change });
      expect(el('#sendStudio').hidden).toBe(true);
      expect(el('#sendStudio').dataset.action).toBeUndefined();
      el('#sendStudio').click();
      dom.updateResources({ ...source, active: 'Web', resources: false, ...change, studioState: 'opened' });
      expect(el('#studioStatus').textContent).not.toContain('Opened in Markdown Studio.');
    }
    expect(sent).toEqual([]);
  });

  it('removes desktop actions on disconnect and keeps the copy warning across tab changes', () => {
    const { dom, el, render, reader, sent, action, click, press } = setup();
    render({ studioSource: '47:3' });
    expect(el('#sendStudio').hidden).toBe(false);
    const back = el(action('return-to-app'));
    click('#moreTools');
    back.click();
    expect(sent.splice(0)).toEqual(['return-to-app']);
    click('#moreTools');
    back.focus();
    dom.ownerDisconnected();
    expect(dom.document.activeElement === el('#moreTools')).toBe(true);
    click('#moreTools');
    press('End');
    press('ArrowUp');
    expect(dom.document.activeElement === el('#writingButton')).toBe(true);
    press('Escape');
    const check = () => {
      expect(back.hidden).toBe(true);
      back.click();
      expect(el('#sendStudio').hidden).toBe(true);
      expect(el('#sendStudio').dataset.action).toBeUndefined();
      el('#sendStudio').click();
      dom.updateResources({ readers: [reader], active: 'Web', resources: false, studioSource: '47:3', studioState: 'opened' });
      expect(el('#studioStatus').hidden).toBe(false);
      expect(el('#studioStatus').textContent).toContain('Browser lost contact with QuireHut.');
      expect(el('#studioStatus').textContent).toMatch(/copy unsaved work/i);
      expect(el('#studioStatus').textContent).toMatch(/paste it into another document and save it before closing Browser/i);
      expect(el('#closeStudioNotice').textContent).toBe(el('#studioStatus').textContent);
    };
    check();
    render({ active: null, readers: [] });
    check();
    render({ studioSource: '52:4', readers: [{ ...reader, id: '52' }] });
    check();
    expect(sent).toEqual([]);
  });

  it('shows inline handoff bar outside main with remember toggle, Library host removal, per-site darken, studioNotice, and remembered review copy', () => {
    const { dom, el, sent, nav, render } = setup();
    const readers = [{ id: 1, title: 'Google', current: true, pinned: false, private: false, loaded: true, eligible: false }];
    render({
      active: 'Web',
      readers,
      studioSource: '1:107',
      theme: 'light',
      studioNotice: 'Sent to Markdown Studio.',
      sitePrefs: {
        currentHost: 'accounts.google.com',
        handoffReason: 'Google sign-in requires your default browser.',
        currentAlwaysExternal: false,
        currentDarkened: false,
        currentCanvas: false,
        alwaysExternal: ['mail.google.com'],
        darkened: [],
        available: true,
      },
      nav: { ...nav, current: 'https://accounts.google.com/signin', external: false },
    });

    // Handoff bar sits outside <main> so it remains visible above live pages
    expect(el('#browserPanel').contains(el('#handoffBar'))).toBe(false);
    expect(el('#handoffBar').hidden).toBe(false);
    // The live region is the reason text, not the container holding the buttons.
    expect(el('#handoffBar').getAttribute('role')).toBe('group');
    expect(el('#handoffBar').querySelector('[role="status"]')?.contains(el('#handoffReason'))).toBe(true);
    expect(el('#handoffBar [role="status"]').querySelector('button,input')).toBeNull();
    expect(el('#handoffReason').textContent).toContain('Google sign-in');
    expect(el('#message').textContent).toBe('Sent to Markdown Studio.');

    el('#handoffOpen').click();
    expect(sent.at(-1)).toBe('external:1');

    const remember = el('#alwaysExternal') as unknown as HTMLInputElement;
    remember.checked = true;
    remember.dispatchEvent(new dom.Event('change'));
    expect(sent.at(-1)).toBe('always-external-on:accounts.google.com');

    expect(el('#sendStudio').hidden).toBe(false);
    el('#sendStudio').click();
    expect(sent.at(-1)).toBe('send-studio:1:107');

    expect(el('#darkenButton').hidden).toBe(false);
    expect(el('#darkenButton').getAttribute('aria-pressed')).toBe('false');
    el('#darkenButton').click();
    expect(sent.at(-1)).toBe('toggle-darken');

    // High Contrast and canvas apps disable per-site darken
    render({
      active: 'Web',
      readers,
      studioSource: null,
      theme: 'contrast',
      sitePrefs: {
        currentHost: 'figma.com',
        handoffReason: null,
        currentAlwaysExternal: false,
        currentDarkened: true,
        currentCanvas: true,
        alwaysExternal: ['mail.google.com'],
        darkened: ['figma.com'],
        available: true,
      },
      nav: { ...nav, current: 'https://figma.com/file/1' },
    });
    expect((el('#darkenButton') as unknown as HTMLButtonElement).disabled).toBe(true);
    expect(el('#darkenButton').getAttribute('aria-pressed')).toBe('false');
    expect(el('#sendStudio').hidden).toBe(true);

    // Library lists remembered external hosts with accessible Remove <host> action
    expect(el('#externalSitesSection').hidden).toBe(false);
    const removeBtn = el('#externalSites').querySelector('button') as unknown as HTMLButtonElement;
    expect(removeBtn.getAttribute('aria-label')).toContain('mail.google.com');
    removeBtn.click();
    expect(sent.at(-1)).toBe('forget-external:mail.google.com');

    // Remembered-site external review preserves the remembered reason
    render({
      active: null,
      readers,
      nav: {
        ...nav,
        review: 'https://mail.google.com/',
        external: true,
        canHandoff: true,
        handoff: true,
        remembered: true,
        serial: 9,
      },
    });
    expect(el('#reviewSummary').textContent).toContain('always open this site in your default browser');
  });

  it('shows Studio handoff results in the toolbar while a Reader page hides main', () => {
    const { el, nav, render } = setup();
    const readers = [{ id: 1, title: 'Guide', current: true, pinned: false, private: false, loaded: true, eligible: false }];
    render({
      active: 'Web',
      readers,
      studioSource: '1:107',
      studioNotice: 'Sent to Markdown Studio.',
      nav: { ...nav, current: 'https://example.org/guide' },
    });
    expect(el('#browserPanel').hidden).toBe(true);
    const status = el('#studioStatus');
    expect(status.hidden).toBe(false);
    expect(status.getAttribute('role')).toBe('status');
    expect(status.textContent).toBe('Sent to Markdown Studio.');
    expect(el('#browserPanel').contains(status)).toBe(false);
    expect(status.closest('header')).toBeNull();

    render({
      active: 'Web',
      readers,
      studioSource: '1:107',
      studioNotice: 'Could not send to Markdown Studio.',
      nav: { ...nav, current: 'https://example.org/guide' },
    });
    expect(el('#studioStatus').textContent).toBe('Could not send to Markdown Studio.');

    // Without a notice, and when <main> is visible, the toolbar status stays hidden.
    render({ active: 'Web', readers, nav: { ...nav, current: 'https://example.org/guide' } });
    expect(el('#studioStatus').hidden).toBe(true);
    render({ active: null, readers: [], studioNotice: 'Sent to Markdown Studio.', nav });
    expect(el('#browserPanel').hidden).toBe(false);
    expect(el('#studioStatus').hidden).toBe(true);
    expect(el('#message').textContent).toBe('Sent to Markdown Studio.');
  });

  it('reports the toolbar chrome height when the handoff bar is shown or hidden', () => {
    const { el, nav, sent, render } = setup();
    const readers = [{ id: 1, title: 'Google', current: true, pinned: false, private: false, loaded: true, eligible: false }];
    const rect = (top: number, bottom: number) => () =>
      ({
        top,
        bottom,
        height: bottom - top,
        left: 0,
        right: 800,
        width: 800,
        x: 0,
        y: top,
        toJSON: () => ({}),
      }) as unknown as DOMRect;
    Object.defineProperty(el('header'), 'getBoundingClientRect', { value: rect(0, 112) });
    Object.defineProperty(el('#handoffBar'), 'getBoundingClientRect', { value: rect(120, 168) });
    render({
      active: 'Web',
      readers,
      sitePrefs: { currentHost: 'accounts.google.com', handoffReason: 'Google sign-in requires your default browser.' },
      nav: { ...nav, current: 'https://accounts.google.com/signin' },
    });
    expect(el('#handoffBar').hidden).toBe(false);
    expect(sent.filter((command) => command.startsWith('chrome-height:'))).toEqual(['chrome-height:168']);

    render({ active: 'Web', readers, sitePrefs: { currentHost: 'example.org', handoffReason: null }, nav });
    expect(el('#handoffBar').hidden).toBe(true);
    expect(sent.filter((command) => command.startsWith('chrome-height:'))).toEqual(['chrome-height:168', 'chrome-height:112']);
  });

  it('keeps focus in the remembered-site list after removing a site', () => {
    const { el, nav, render } = setup();
    const library = (alwaysExternal: string[]) => render({ active: null, libraryOpen: true, sitePrefs: { alwaysExternal }, nav });
    library(['a.example', 'b.example', 'c.example']);
    const buttons = () => Array.from(el('#externalSites').querySelectorAll<HTMLElement>('button'));
    const button = (index: number) => buttons()[index]!;
    const active = () => el('#externalSites').ownerDocument.activeElement;
    button(1).focus();
    button(1).click();
    library(['a.example', 'c.example']);
    expect(button(1).getAttribute('aria-label')).toContain('c.example');
    expect(active()).toBe(button(1));

    button(1).focus();
    button(1).click();
    library(['a.example']);
    expect(active()).toBe(button(0));

    button(0).focus();
    button(0).click();
    library([]);
    expect(el('#externalSitesSection').hidden).toBe(true);
    expect(active()).toBe(el('#library h1'));
  });

  it('explains unloading and reloading in the tab menu and accepts custom idle minutes', () => {
    const { dom, el, nav, sent, render, reader, tabMenu } = setup();
    render({
      active: 'Web',
      resources: true,
      policy: 'balanced',
      idleMinutes: 10,
      readers: [
        { ...reader, id: '1', title: 'docs.example.org', current: true, loaded: true, canSuspend: false },
        { ...reader, id: '2', title: 'wiki.example.org', current: false, loaded: true, canSuspend: true },
        { ...reader, id: '3', title: 'notes.example.org', current: false, loaded: false, suspended: true, blank: false },
      ],
      nav: { ...nav, current: 'https://docs.example.org/' },
    });

    expect(el('#tabs').querySelector('.tabAction, [data-action^="suspend-"], [data-action^="wake-"]')).toBeNull();
    const unloadBtn = tabMenu('2').querySelector<HTMLElement>('[data-action="suspend-tab:2"]');
    expect(unloadBtn).not.toBeNull();
    expect(unloadBtn!.textContent).toBe('Unload');
    expect(unloadBtn!.getAttribute('aria-label')).toContain('Unload');
    expect(unloadBtn!.title).toContain('reload');
    unloadBtn!.click();
    const wakeBtn = tabMenu('3').querySelector<HTMLElement>('[data-action="wake-tab:3"]');
    expect(wakeBtn).not.toBeNull();
    expect(wakeBtn!.getAttribute('aria-label')).toContain('Reload');
    wakeBtn!.click();

    const idleInput = el('#idleMinutes') as unknown as HTMLInputElement;
    expect(idleInput.value).toBe('10');
    idleInput.value = '5';
    idleInput.dispatchEvent(new dom.window.Event('change'));

    expect(sent).toContain('suspend-tab:2');
    expect(sent).toContain('wake-tab:3');
    expect(sent).toContain('idle:5');
  });

  it('can restore readable tabs without claiming a protected session can be saved or dismissed', () => {
    const { el, nav, render, sent, click } = setup();
    const session = { enabled: true, available: false, canRestore: true, tabCount: 2 };
    const sessionNotice = 'Only part of the saved session could be read.';
    const sitePrefs = { available: false, notice: 'Site preferences could not be read.' };
    render({ active: null, session, sessionNotice, sitePrefs, nav });
    expect(el('#sessionRestore').hidden).toBe(false);
    expect(el('#message').textContent).toContain(sessionNotice);
    expect(el('#message').textContent).toContain(sitePrefs.notice);
    expect(el('#dismissSessionBtn').hasAttribute('disabled')).toBe(true);
    click('#dismissSessionBtn');
    click('#restoreSessionBtn');
    expect(sent).toEqual(['restore-session']);
    render({ active: null, session, sitePrefs, libraryOpen: true });
    expect(el('#libraryStatus').textContent).not.toContain('Addresses of open tabs are kept');
    expect(el('#libraryStatus').textContent).toContain('unavailable');
    expect(el('#sitePrefsList').textContent).toContain('unavailable');
    render({ active: null, session });
    click('#customize');
    click('#reopenTabs');
    expect(sent.at(-1)).toBe('reopen-off');
    render({ active: null, session: { available: false, enabled: false } });
    expect(el('#reopenTabs').hasAttribute('disabled')).toBe(true);
    expect(el('#reopenHelp').textContent).toContain('unavailable');
  });

  it('reports site preference failures alongside other notices and keeps them out of private tabs', () => {
    const { dom, el, reader, nav, render } = setup();
    const sitePrefs = {
      available: false,
      currentHost: 'example.org',
      handoffReason: 'Use your browser.',
      notice: 'Site preferences could not be saved.',
    };
    const sessionNotice = 'Open tabs could not be saved.';
    render({ sitePrefs, sessionNotice });
    expect(el('#studioStatus').hidden).toBe(false);
    expect(el('#studioStatus').textContent).toContain(sitePrefs.notice);
    expect(el('#studioStatus').textContent).toContain(sessionNotice);
    expect(el('#darkenButton').hasAttribute('disabled')).toBe(true);
    expect(el('#alwaysExternal').hasAttribute('disabled')).toBe(true);
    render({ readers: [{ ...reader, live: true }] });
    dom.updatePage({ id: reader.id, nav, sitePrefs, saved: false });
    expect(el('#studioStatus').textContent).toBe(sitePrefs.notice);
    dom.updatePage({ id: reader.id, nav, sitePrefs: { available: true, notice: null }, saved: false });
    expect(el('#studioStatus').hidden).toBe(true);
    render({ sitePrefs, sessionNotice, readers: [{ ...reader, private: true }] });
    expect(el('#studioStatus').hidden).toBe(true);
    expect(el('#message').textContent).toBe('');
  });

  it('offers session restore on non-private Home/Library and hides it in private tabs', () => {
    const { el, nav, sent, render, reader } = setup();
    render({
      active: null,
      readers: [{ ...reader, id: '1', current: true, loaded: false, blank: true }],
      session: { canRestore: true, tabCount: 3, restored: false, available: true },
      nav,
    });
    expect(el('#sessionRestore').hidden).toBe(false);
    expect(el('#sessionRestoreText').textContent).toContain('3 tabs');
    el('#restoreSessionBtn').click();
    el('#dismissSessionBtn').click();
    expect(sent).toContain('restore-session');
    expect(sent).toContain('dismiss-session');

    // Private tabs never surface saved sessions.
    render({
      active: null,
      readers: [{ ...reader, id: '2', current: true, private: true, loaded: false, blank: true }],
      session: { canRestore: true, tabCount: 3, restored: false, available: true },
      nav,
    });
    expect(el('#sessionRestore').hidden).toBe(true);

    // Session notice is announced in toolbar status when a live page hides <main>.
    render({
      active: 'Web',
      readers: [{ ...reader, id: '1', title: 'docs.example.org', current: true, loaded: true }],
      sessionNotice: 'Restored 3 tabs. Each one loads when you open it.',
      nav: { ...nav, current: 'https://docs.example.org/' },
    });
    expect(el('#studioStatus').hidden).toBe(false);
    expect(el('#studioStatus').textContent).toContain('Restored 3 tabs');
  });

  it('renders split view controls, keyboard shortcut, badge, and dynamic toolbar height', () => {
    const { dom, el, nav, sent, render, reader } = setup();
    const rect = (top: number, bottom: number) => () =>
      ({
        top,
        bottom,
        height: bottom - top,
        left: 0,
        right: 800,
        width: 800,
        x: 0,
        y: top,
        toJSON: () => ({}),
      }) as unknown as DOMRect;
    Object.defineProperty(el('header'), 'getBoundingClientRect', { value: rect(0, 112) });
    Object.defineProperty(el('#splitBar'), 'getBoundingClientRect', { value: rect(112, 156) });

    render({
      active: 'Web',
      split: '2',
      splitLeft: '1',
      readers: [
        { ...reader, id: '1', title: 'docs.example.org', current: true, loaded: true },
        { ...reader, id: '2', title: 'wiki.example.org', current: false, split: true, loaded: true },
      ],
      nav: { ...nav, current: 'https://docs.example.org/' },
    });

    expect(el('#splitButton').hidden).toBe(false);
    expect(el('#splitButton').getAttribute('aria-pressed')).toBe('true');
    expect(el('#splitBar').hidden).toBe(false);
    expect(el('#splitStatus').textContent).toContain('docs.example.org');
    expect(el('#splitStatus').textContent).toContain('wiki.example.org');
    expect(sent).toContain('chrome-height:156');
    expect(el('#splitStatus').textContent).toBe('Split view: docs.example.org and wiki.example.org');

    const tabs = dom.document.querySelectorAll('#tabs .tab');
    expect(tabs[1]!.classList.contains('split')).toBe(true);
    expect(tabs[1]!.textContent).toContain('Split');

    el('#splitSwap').click();
    el('#splitClose').click();
    dom.document.body.dispatchEvent(
      new dom.window.KeyboardEvent('keydown', { key: 'S', ctrlKey: true, shiftKey: true, bubbles: true }),
    );
    expect(sent).toContain('split-swap');
    expect(sent).toContain('split-close');
    expect(sent).toContain('split-toggle');
  });

  it('names split panes from left to right and follows a site that moves on', () => {
    const { dom, el, render, reader, nav } = setup();
    const readers = [
      { ...reader, id: '1', title: 'https://docs.example.org', live: true, current: true },
      { ...reader, id: '2', title: 'https://wiki.example.org', live: true, current: false, split: true },
    ];
    render({ split: '2', splitLeft: '2', readers, nav });
    expect(el('#splitStatus').textContent).toBe('Split view: https://wiki.example.org and https://docs.example.org');
    dom.updateTab({ id: '2', origin: 'https://login.example.net' });
    expect(el('#splitStatus').textContent).toBe('Split view: https://login.example.net and https://docs.example.org');
    // The start page covers both panes, so nothing is side by side.
    render({ active: null, split: '2', splitLeft: '2', readers, nav });
    expect(el('#splitBar').hidden).toBe(true);
  });

  it('shows whether the page is darkened after a live tab moves to another site', () => {
    const { dom, el, render, reader, nav } = setup();
    const site = (currentHost: string, currentDarkened: boolean) => ({ currentHost, currentDarkened });
    render({ readers: [{ ...reader, live: true }], sitePrefs: site('example.org', true), nav });
    expect(el('#darkenButton').getAttribute('aria-pressed')).toBe('true');
    dom.updatePage({ id: '47', nav, saved: false, sitePrefs: site('example.net', false) });
    expect(el('#darkenButton').getAttribute('aria-pressed')).toBe('false');
  });

  it('keeps open tabs for next time only after a choice that says so', () => {
    const { el, render, reader, sent, nav, library } = setup();
    const readers = [{ ...reader, loaded: false, blank: true }];
    render({ active: null, readers, session: { enabled: false }, nav });
    const box = el('#reopenTabs') as HTMLInputElement;
    expect(box.checked).toBe(false);
    expect(el('#' + box.getAttribute('aria-describedby')!).textContent).toContain('on this device');
    box.click();
    expect(sent.at(-1)).toBe('reopen-on');
    render({ active: null, readers, session: { enabled: true }, nav, library, libraryOpen: true });
    expect(box.checked).toBe(true);
    expect(el('#libraryStatus').textContent).toContain('Addresses of open tabs are kept');
  });

  it('filters site preferences in Library, shows default-deny permissions, and restores focus on reset/clear', () => {
    const { dom, el, nav, sent, render } = setup();
    const openLibrary = (sites: Array<{ host: string; alwaysExternal: boolean; darkened: boolean }>) =>
      render({
        active: null,
        libraryOpen: true,
        sitePrefs: {
          alwaysExternal: sites.filter((s) => s.alwaysExternal).map((s) => s.host),
          darkened: sites.filter((s) => s.darkened).map((s) => s.host),
          sites,
        },
        nav,
      });

    openLibrary([
      { host: 'docs.example.org', alwaysExternal: false, darkened: true },
      { host: 'mail.example.org', alwaysExternal: true, darkened: true },
    ]);

    expect(el('#permissionsPosture').textContent).toContain('blocked for all sites');
    expect(el('#sitePrefsList').textContent).toContain('docs.example.org');
    expect(el('#sitePrefsList').textContent).toContain('Always external');
    expect(el('#sitePrefsList').textContent).toContain('Darken page');
    expect(el('#clearSitePrefs').hidden).toBe(false);

    // Filter narrows the site preferences list.
    const filter = el('#filter') as unknown as HTMLInputElement;
    filter.value = 'mail';
    filter.dispatchEvent(new dom.window.Event('input'));
    expect(el('#sitePrefsList').textContent).toContain('mail.example.org');
    expect(el('#sitePrefsList').textContent).not.toContain('docs.example.org');
    filter.value = '';
    filter.dispatchEvent(new dom.window.Event('input'));

    // Resetting one host sends reset-site-prefs and keeps focus in the list.
    const resetBtn = el('#sitePrefsList').querySelector(
      'button[aria-label*="Reset site preferences for docs.example.org"]',
    ) as unknown as HTMLButtonElement;
    resetBtn.focus();
    resetBtn.click();
    expect(sent).toContain('reset-site-prefs:docs.example.org');
    openLibrary([{ host: 'mail.example.org', alwaysExternal: true, darkened: true }]);
    expect(el('#sitePrefsList').contains(dom.document.activeElement)).toBe(true);

    // Clearing all sends clear-site-prefs and restores focus to #library h1.
    el('#clearSitePrefs').focus();
    el('#clearSitePrefs').click();
    expect(sent).toContain('clear-site-prefs');
    openLibrary([]);
    expect(el('#clearSitePrefs').hidden).toBe(true);
    expect(dom.document.activeElement).toBe(el('#library h1'));
  });

  it('keeps keyboard focus on the tab strip after Unload and Reload and guards cleared idleMinutes', () => {
    const { dom, el, nav, sent, render, reader, press } = setup();
    const baseReaders = [
      { ...reader, id: '1', title: 'docs.example.org', current: true, loaded: true, canSuspend: false },
      { ...reader, id: '2', title: 'wiki.example.org', current: false, loaded: true, canSuspend: true },
    ];
    render({ active: 'Web', resources: false, readers: baseReaders, nav: { ...nav, current: 'https://docs.example.org/' } });

    const tab = el('#tabs [data-action="select-tab:2"]');
    tab.focus();
    press('F10', true);
    const unloadBtn = el('#tabMenu [data-action="suspend-tab:2"]');
    unloadBtn.focus();
    unloadBtn.click();
    render({
      active: 'Web',
      resources: false,
      readers: [
        baseReaders[0]!,
        {
          ...reader,
          id: '2',
          title: 'wiki.example.org',
          current: false,
          loaded: false,
          suspended: true,
          blank: false,
          canSuspend: false,
        },
      ],
      nav: { ...nav, current: 'https://docs.example.org/' },
    });
    expect(dom.document.activeElement).toBe(tab);
    press('F10', true);
    const wakeBtn = el('#tabMenu [data-action="wake-tab:2"]');
    wakeBtn.focus();
    wakeBtn.click();
    render({
      active: 'Web',
      resources: false,
      readers: [
        { ...reader, id: '1', title: 'docs.example.org', current: false, loaded: true, canSuspend: true },
        { ...reader, id: '2', title: 'wiki.example.org', current: true, loaded: true, suspended: false, canSuspend: false },
      ],
      nav: { ...nav, current: 'https://wiki.example.org/' },
    });
    const tabBtn = dom.document.querySelector('#tabs [data-action="select-tab:2"]') as unknown as HTMLButtonElement;
    expect(dom.document.activeElement).toBe(tabBtn);

    // Clearing #idleMinutes sends idle:0 instead of idle:NaN.
    render({ active: null, resources: true, policy: 'balanced', idleMinutes: 10, readers: baseReaders, nav });
    const idleInput = el('#idleMinutes') as unknown as HTMLInputElement;
    idleInput.value = '';
    idleInput.dispatchEvent(new dom.window.Event('change'));
    expect(sent).not.toContain('idle:NaN');
    expect(sent).toContain('idle:0');
  });

  it('restores focus to Library filter when dismissing the previous session banner in Library', () => {
    const { dom, el, nav, render, reader } = setup();
    render({
      active: null,
      libraryOpen: true,
      readers: [{ ...reader, id: '1', current: true, loaded: false, blank: true }],
      session: { canRestore: true, tabCount: 2, restored: false, available: true },
      nav,
    });
    el('#dismissSessionBtn').focus();
    el('#dismissSessionBtn').click();
    render({
      active: null,
      libraryOpen: true,
      readers: [{ ...reader, id: '1', current: true, loaded: false, blank: true }],
      session: { canRestore: false, tabCount: 0, restored: false, available: true },
      nav,
    });
    expect(el('#sessionRestore').hidden).toBe(true);
    expect(dom.document.activeElement).toBe(el('#filter'));
  });
});
