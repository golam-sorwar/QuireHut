// @vitest-environment node
import { Window, type HTMLElement, type HTMLInputElement, type HTMLTextAreaElement } from 'happy-dom';
import { describe, expect, it, onTestFinished } from 'vitest';
import toolbar from '../src-tauri/src/browser/controls.html?raw';
import writing from '../src-tauri/src/browser/writing.html?raw';

function setup() {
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
    rewriteResult(value: { text: string; error: string }): void;
  };
  onTestFinished(() => dom.close());
  const sent: string[] = [];
  Object.assign(dom, { ipc: { postMessage: (command: string) => sent.push(command) } });
  dom.document.write(toolbar.replace('<!--WRITING-->', () => writing));
  for (const script of dom.document.querySelectorAll('script')) dom.eval(script.textContent);
  const el = (selector: string) => dom.document.querySelector<HTMLElement>(selector)!;
  const click = (selector: string) => el(selector).click();
  const action = (name: string) => '[data-action="' + name + '"]';
  const address = el('#address') as HTMLInputElement;
  const key = (key: string, ctrlKey = true, shiftKey = false) =>
    address.dispatchEvent(new dom.KeyboardEvent('keydown', { key, bubbles: true, cancelable: true, ctrlKey, shiftKey }));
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
    back: false,
    forward: false,
  };
  const base = {
    nav,
    active: 'Web',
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
  return { dom, sent, click, el, action, key, address, reader, readers, nav, library, render };
}

describe('Browser tabs and library', () => {
  it('switches and closes only the addressed reader and keeps shortcuts in the trusted toolbar', () => {
    const { el, click, action, sent, key, render } = setup();
    expect(el(action('select-tab:47')).getAttribute('aria-current')).toBe('true');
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
    click('#outside');
    expect(sent.at(-1)).toBe('outside:17');
  });

  it('keeps localhost external when isolation is unavailable or this tab is private', () => {
    const { el, sent, render, nav, click, reader } = setup();
    const pending = { ...nav, external: true, review: 'http://localhost:8000/' };
    render({ active: null, nav: pending });
    expect(el('#outsideOnly').hidden).toBe(false);
    expect(el('#local').hidden).toBe(true);
    click('#local');
    render({ active: null, nav: { ...pending, local: true }, readers: [{ ...reader, private: true }] });
    expect(el('#local').hidden).toBe(true);
    expect(el('#localMode').hidden).toBe(true);
    expect(el('#writingButton').hidden).toBe(true);
    expect(el('.tab.active').textContent).toContain('Private');
    click('#local');
    expect(sent).toEqual([]);
  });

  it('shows the trusted local origin and opens another session by tab ID, never by page text', () => {
    const { dom, el, sent, render, nav, click, reader, address, key, action } = setup();
    const origin = 'http://127.0.0.1:8000';
    const local = { ...reader, local: true, origin, title: 'Session 1' };
    const state = { readers: [local], nav: { ...nav, current: origin, back: true, forward: true } };
    render(state);
    expect(address.value).toBe(origin);
    expect(dom.document.querySelectorAll('#http')).toHaveLength(1);
    expect(el('#http').hidden).toBe(false);
    expect(el('#addressIcon').hasAttribute('hidden')).toBe(true);
    for (const name of ['back', 'forward', 'reload']) expect(el('#' + name).hasAttribute('disabled')).toBe(true);
    key('r');
    expect(el('#http').textContent).toContain('HTTP');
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
    expect(el('#http').hidden).toBe(true);
    expect(el('#addressIcon').hasAttribute('hidden')).toBe(false);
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
      loaded: ['Admin', 'Guide'],
      readers: [{ ...reader, blank: true, loaded: false, current: false }],
      resources: true,
      protected: true,
      eligible: false,
    };
    render(state);
    expect(el('#summary').textContent).toContain('2 loaded');
    expect(el(action('Admin')).getAttribute('aria-current')).toBe('true');
    expect(el('#unload').hasAttribute('disabled')).toBe(true);
    click(action('protect'));
    render({ ...state, protected: false, eligible: true });
    click('#unload');
    key('Escape', false);
    key('w');
    expect(sent).toEqual(['protect', 'unload', 'resources', 'close-Admin']);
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
  });
});
