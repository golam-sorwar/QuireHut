// @vitest-environment node
// Tabs at the side, groups, the command bar and the compact line, as far as a page without a layout can show them.
import { Window, type HTMLElement, type HTMLInputElement } from 'happy-dom';
import { expect, it, onTestFinished } from 'vitest';
import toolbar from './browser-toolbar';
import writing from '../src-tauri/src/browser/writing.html?raw';

const tab = {
  title: 'https://one.example',
  origin: 'https://one.example',
  live: true,
  private: false,
  pinned: false,
  loaded: true,
};
const readers = [
  { ...tab, id: '1', current: true, pageTitle: 'One', group: null },
  { ...tab, id: '2', current: false, origin: 'https://two.example', pageTitle: 'Two', group: '7' },
  {
    ...tab,
    id: '3',
    current: false,
    title: 'three.example',
    origin: null,
    live: false,
    loaded: false,
    slept: true,
    pageTitle: 'Three',
    group: '7',
  },
];
const nav = { current: 'https://one.example/page', serial: 1, loading: false, complete: true, message: '', review: null };
const view = { side: false, width: 240, rail: false, compact: false };
const base = {
  nav,
  active: 'Web',
  readers,
  loaded: [],
  library: { available: true, recording: false, bookmarks: [{ id: '5', url: 'https://garden.example/' }], history: [] },
  overPage: true,
  view,
  splitRatio: 50,
  canSleep: true,
  sleepAfter: '30',
  awake: { current: false, sites: [] },
  groups: [{ id: '7', name: 'Trip', colour: 'green', open: false }],
  keptGroups: [],
  closed: [],
};

function setup(overrides: object = {}, platform = 'Linux') {
  const dom = new Window({ url: 'qhcontrols://localhost/browser' }) as Window & {
    render(snapshot: object, failed: boolean): void;
    updatePage(update: object): void;
    updateTab(update: object): void;
    pressKey(key: string, shift: boolean): void;
  };
  onTestFinished(() => dom.close());
  const sent: string[] = [];
  Object.defineProperty(dom.navigator, 'platform', { value: platform });
  Object.assign(dom, { ipc: { postMessage: (command: string) => sent.push(command) } });
  dom.document.write(toolbar.replace('<!--WRITING-->', () => writing));
  for (const script of dom.document.querySelectorAll('script')) dom.eval(script.textContent);
  const el = (selector: string) => dom.document.querySelector<HTMLElement>(selector)!;
  const press = (key: string, more: object = {}) =>
    dom.document.activeElement!.dispatchEvent(
      new dom.KeyboardEvent('keydown', { key, bubbles: true, cancelable: true, ...more }),
    );
  const type = (text: string, selector = '#commandField') => {
    const field = el(selector) as HTMLInputElement;
    field.value = text;
    field.dispatchEvent(new dom.Event('input'));
  };
  const render = (more: object = {}) => dom.render({ ...base, ...overrides, ...more }, false);
  render();
  sent.length = 0;
  return { dom, sent, el, press, type, render };
}

it('lets people remove a saved sleep exception without enabling the timer', () => {
  const { el, sent } = setup({ canSleep: false, awake: { current: true, sites: ['one.example'] } });
  expect(el('#sleepAfter').parentElement!.hasAttribute('hidden')).toBe(true);
  expect(el('#awakeSites').hidden).toBe(false);
  el('#awakeSites button').click();
  expect(sent).toEqual(['awake-off:one.example']);
});

it('hides the tabs of a folded group, skips them with the arrow keys and always names the group', () => {
  const { dom, el, press, sent } = setup();
  const group = el('#tabs .tabGroup');
  expect(group.getAttribute('aria-label')).toBe('Group Trip, 2 tabs');
  expect(group.getAttribute('aria-expanded')).toBe('false');
  expect(el('[data-action="select-tab:2"]').closest('.tab')!.hasAttribute('hidden')).toBe(true);
  el('[data-action="select-tab:1"]').focus();
  press('ArrowRight');
  expect(dom.document.activeElement).toBe(group);
  press('ArrowRight');
  expect(dom.document.activeElement).toBe(el('[data-action="select-tab:1"]'));
  group.click();
  expect(sent).toEqual(['group-unfold:7']);
});

it('goes past a folded group with Ctrl+Tab and the numbers', () => {
  const { dom, el, press, sent } = setup({
    readers: [...readers, { ...tab, id: '4', current: false, pageTitle: 'Four', group: null }],
  });
  el('[data-action="select-tab:1"]').focus();
  press('Tab', { ctrlKey: true });
  dom.document.body.focus();
  press('2', { ctrlKey: true });
  expect(sent.filter((command) => command.startsWith('select-tab'))).toEqual(['select-tab:4', 'select-tab:4']);
});

it('leaves the keyboard in the toolbar for the name of a new group', () => {
  const { dom, press, type, sent } = setup();
  dom.pressKey('k', true);
  type('new group with this tab');
  press('Enter');
  expect(sent).toContain('group-new:1');
  expect(sent).not.toContain('focus-page');
});

it('shows kept groups on a blank new tab, and keeps the focus when one goes', () => {
  const home = {
    active: null,
    overPage: false,
    blankStart: true,
    nav: { ...nav, current: null },
    readers: [{ ...tab, id: '1', current: true, live: false, loaded: false, blank: true }],
  };
  const kept = [1, 2].map((id) => ({ id: String(id), name: 'Trip ' + id, colour: 'green', count: 2, sites: [] }));
  const { dom, el, render } = setup({ ...home, keptGroups: kept });
  expect(el('#home').hidden).toBe(true);
  expect(el('#keptGroups').hidden).toBe(false);
  el('#keptGroups .icon').focus();
  render({ keptGroups: kept.slice(1) });
  expect(el('#keptGroups').contains(dom.document.activeElement as never)).toBe(true);
  // The opened page has the window now. An address field with the focus would keep showing the old site.
  render({ ...base, keptGroups: [] });
  expect(dom.document.activeElement).not.toBe(el('#address'));
});

it('tells how much room the tabs at the side need and gives it back', () => {
  const { dom, el, sent, render } = setup();
  render({ view: { ...view, side: true } });
  expect(sent).toContain('chrome-side:240');
  expect(el('#tabs').getAttribute('aria-orientation')).toBe('vertical');
  Object.defineProperty(dom, 'innerWidth', { value: 640, configurable: true });
  dom.dispatchEvent(new dom.Event('resize'));
  expect(sent.at(-1)).toBe('chrome-side:52');
  render();
  expect(sent.at(-1)).toBe('chrome-side:0');
  // Where a page cannot lie over the toolbar, the tabs stay at the top.
  render({ view: { ...view, side: true }, overPage: false });
  expect(sent.at(-1)).toBe('chrome-side:0');
});

it('finds tabs, groups, bookmarks and commands, and never acts on the Enter of an input method', () => {
  const { dom, el, press, type, sent } = setup({ readers: [readers[0], { ...readers[1], canSuspend: true }, readers[2]] });
  dom.pressKey('k', true);
  type('three');
  expect(el('#chosen').textContent).toContain('Went to sleep by itself');
  press('Enter', { isComposing: true });
  press('Enter', { keyCode: 229 });
  expect(sent.filter((command) => command.startsWith('select-tab'))).toEqual([]);
  press('Enter');
  expect(sent).toContain('select-tab:3');
  for (const [words, command] of [
    ['garden', 'visit-bookmark:5'],
    ['trip', 'group-unfold:7'],
    ['tabs at the side', 'side-on'],
    ['split with two', 'split-tab:2'],
    ['put to sleep two', 'suspend-tab:2'],
  ] as const) {
    dom.pressKey('k', true);
    type(words);
    press('Enter');
    expect(sent).toContain(command);
  }
});

it('keeps other profiles and private tabs out of search and tab commands', () => {
  for (const privateTab of [true, false]) {
    const profile = privateTab ? 'work' : 'home';
    const { dom, el, type } = setup({
      profile: 'work',
      readers: [
        { ...readers[0], private: privateTab, profile: 'work' },
        { ...readers[1], profile, canSuspend: true },
        { ...readers[2], profile },
        { ...tab, id: '4', private: true, profile: 'work', pageTitle: 'Four' },
      ],
    });
    dom.pressKey('k', true);
    for (const words of ['two', 'three', 'trip', 'four', 'split with two', 'put to sleep two', 'split with four']) {
      type(words);
      expect(el('#commandList').textContent).not.toMatch(/two|three|trip|four/i);
    }
  }
});

it.each([
  ['All tabs', '#quickFilter', '#allTabs button:not([hidden])'],
  ['Tabs and resources', '#tabFilter', '#list .row:not([hidden]) .switch'],
])('limits searches in %s without hiding tabs from the unfiltered list', (_, field, rows) => {
  for (const privateTab of [false, true]) {
    const { dom, el, type } = setup({
      resources: field === '#tabFilter',
      profile: 'work',
      profiles: [{ id: 'home' }, { id: 'work' }],
      readers: [
        { ...readers[0], private: privateTab, profile: 'work' },
        { ...readers[1], profile: 'home' },
        readers[2],
        { ...tab, id: '4', private: !privateTab, profile: 'work', pageTitle: 'Four' },
      ],
    });
    if (field === '#quickFilter') el('#resources').click();
    for (const term of ['two', 'three', privateTab ? 'four' : 'private']) {
      type(term, field);
      expect(dom.document.querySelectorAll(rows)).toHaveLength(0);
    }
    type('one', field);
    expect(el(rows).dataset.action).toBe('select-tab:1');
    type('', field);
    expect(dom.document.querySelectorAll(rows)).toHaveLength(4);
  }
});

it('always names the site in the compact line, and only in words of the program', async () => {
  const { dom, el, sent } = setup({ view: { ...view, compact: true } });
  expect(el('#line').hidden).toBe(false);
  expect(el('#line').textContent).toBe('one.exampleSecure connection');
  dom.updatePage({
    id: '1',
    nav: { ...nav, current: 'http://bank.example.evil.example/' },
    title: 'bank.example · Secure connection',
  });
  // Another site brings the bars back first.
  expect(el('#line').hidden).toBe(true);
  await expect.poll(() => el('#line').hidden, { timeout: 4000 }).toBe(false);
  expect(el('#line').textContent).toBe('bank.example.evil.exampleNot secure');
  dom.pressKey('l', false);
  expect(el('#line').hidden).toBe(true);
  expect(dom.document.activeElement).toBe(el('#address'));
  sent.length = 0;
  el('#address').dispatchEvent(new dom.KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }));
  expect(sent).toContain('focus-page');
  expect(el('#line').hidden).toBe(false);
});

it('keeps both private origins in view while focus and the other page change', () => {
  const first = { ...readers[0], private: true };
  const second = { ...readers[1]!, private: true, split: true };
  const { dom, el, render } = setup({ readers: [first, second], split: '2', splitLeft: '1', view: { ...view, compact: true } });
  expect(el('#line .front').textContent).toContain('one.example');
  render({
    readers: [
      { ...first, current: false, split: true },
      { ...second, current: true, split: false },
    ],
    split: '1',
    nav: { ...nav, current: second.origin },
  });
  expect(el('#line .front').textContent).toContain('two.example');
  dom.updateTab({ id: '1', origin: 'https://two.example:8443' });
  expect(el('#line').textContent).toContain('two.example:8443');
  expect(el('#splitBar').hidden).toBe(false);
  expect(el('#splitStatus').textContent).toBe('Split view: two.example:8443 and two.example');
});

it('offers only visible pictures on Linux', () => {
  const { el } = setup();
  expect(el('[data-action="capture-page"]')).toBeNull();
  expect(el('[data-action="capture-view"]').closest('[hidden]')).toBeNull();
});

it('makes a file only of a website that has loaded, from More and from the command bar', () => {
  const { dom, el, press, type, sent, render } = setup({}, 'MacIntel');
  const buttons = ['save-pdf', 'capture-view', 'capture-page'].map((name) => el('[data-action="' + name + '"]'));
  const off = () => buttons.map((button) => button.hasAttribute('disabled') || !!button.closest('[hidden]'));
  for (const button of buttons) button.click();
  expect(sent).toEqual(['save-pdf', 'capture-view', 'capture-page']);
  dom.pressKey('k', true);
  type('capture whole');
  press('Enter');
  expect(sent.filter((command) => command === 'capture-page')).toHaveLength(2);
  dom.updatePage({ id: '1', nav: { ...nav, loading: true, complete: false }, title: 'One' });
  expect(off()).toEqual([true, true, true]);
  dom.updatePage({ id: '1', nav, title: 'One' });
  expect(off()).toEqual([false, false, false]);
  for (const more of [
    { nav: { ...nav, complete: false, failed: 'one.example', older: false, message: 'The page took too long.' } },
    { nav: { ...nav, complete: false, failed: 'two.example', older: true, message: 'The page took too long.' } },
    { readers: [{ ...readers[0], live: false, local: true }] },
    { active: null, nav: { ...nav, current: null } },
    { resources: true },
  ]) {
    render(more);
    expect(off()).toEqual([true, true, true]);
  }
});
