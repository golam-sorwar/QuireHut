import { enableAutoUnmount, mount } from '@vue/test-utils';
import { afterEach, expect, it, vi } from 'vitest';
import SidePanel from '@/components/work/SidePanel.vue';
import EmptyScreen from '@/components/work/EmptyScreen.vue';
import NoticeLine from '@/components/work/NoticeLine.vue';
import NextSteps from '@/components/work/NextSteps.vue';

enableAutoUnmount(afterEach);
afterEach(() => {
  vi.unstubAllGlobals();
  document.body.replaceChildren();
});

const action = (label: string) => ({ label, run: vi.fn() });
const name = 'Autumn orders '.repeat(24) + '.csv';

function narrow() {
  const box = document.createElement('div');
  box.style.width = '380px';
  document.body.append(box);
  return box;
}

function activate(button: Element) {
  expect(button).toBeInstanceOf(HTMLButtonElement);
  const target = button as HTMLButtonElement;
  expect(target.type).toBe('button');
  expect(target.tabIndex).toBe(0);
  target.focus();
  expect(document.activeElement).toBe(target);
  target.click();
}

it('switches the single narrow side panel, respects handled keys and returns to the opener', async () => {
  const box = narrow(),
    opener = document.createElement('button');
  box.append(opener);
  opener.focus();
  const w = mount(SidePanel, { attachTo: box, props: { title: 'Filter' }, slots: { default: '<input aria-label="Campus" />' } });
  expect(document.activeElement).toBe(w.get('button').element);
  await w.setProps({ title: 'Clean' });
  expect(w.findAll('aside')).toHaveLength(1);
  expect(w.get('h2').text()).toBe('Clean');
  const input = w.get('input');
  input.element.focus();
  const handled = new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true });
  handled.preventDefault();
  input.element.dispatchEvent(handled);
  expect(w.emitted('close')).toBeUndefined();
  await input.trigger('keydown', { key: 'Escape' });
  expect(w.emitted('close')).toHaveLength(1);
  w.unmount();
  expect(document.activeElement).toBe(opener);
});

it('keeps the file button and example in keyboard order on a narrow start screen', () => {
  const primary = action('Open spreadsheet'),
    example = action('Try an example');
  const w = mount(EmptyScreen, {
    attachTo: narrow(),
    props: { sentence: 'Open a spreadsheet to see its rows.', primary, example },
  });
  expect(w.findAll('.primary')).toHaveLength(1);
  expect(w.findAll('button').map((button) => button.text())).toEqual([primary.label, example.label]);
  for (const button of w.findAll('button')) activate(button.element);
  expect(primary.run).toHaveBeenCalledOnce();
  expect(example.run).toHaveBeenCalledOnce();
});

it.each(['info', 'check', 'failed'] as const)('keeps a focused action beside a narrow %s notice', (tone) => {
  const details = action('Details');
  const w = mount(NoticeLine, { attachTo: narrow(), props: { tone, message: 'Check ' + name, action: details } });
  expect(w.get(tone === 'failed' ? '[role="alert"]' : '[role="status"]').text()).toContain(name);
  expect(w.get('button').text()).toBe(details.label);
  activate(w.get('button').element);
  expect(details.run).toHaveBeenCalledOnce();
});

it('offers at most three keyboard stops after saving a long result name in a narrow pane', () => {
  const actions = ['Open', 'Show in folder', 'Print', 'Share'].map(action);
  const w = mount(NextSteps, { attachTo: narrow(), props: { name, actions } });
  expect(w.text()).toContain(name);
  expect(w.findAll('button')).toHaveLength(3);
  for (const button of w.findAll('button')) activate(button.element);
  expect(actions.map((item) => item.run.mock.calls.length)).toEqual([1, 1, 1, 0]);
});
