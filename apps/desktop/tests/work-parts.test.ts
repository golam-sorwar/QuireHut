import { enableAutoUnmount, mount } from '@vue/test-utils';
import { nextTick } from 'vue';
import { afterEach, expect, it, vi } from 'vitest';
import WorkspaceBar from '@/components/work/WorkspaceBar.vue';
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

it('keeps the main action beside More, returns focus on Escape and unfolds on resize', async () => {
  let resize!: (width: number) => void;
  vi.stubGlobal(
    'ResizeObserver',
    class {
      constructor(private callback: () => void) {}
      observe(el: HTMLElement) {
        resize = (width) => {
          Object.defineProperty(el, 'clientWidth', { configurable: true, value: width });
          this.callback();
        };
        resize(380);
      }
      disconnect() {}
    },
  );
  const primary = action('Save a copy'),
    find = action('Find'),
    filter = action('Filter');
  const w = mount(WorkspaceBar, {
    attachTo: narrow(),
    props: { name, state: 'Read only', primary, actions: [{ ...find, disabled: true }, filter] },
  });
  await nextTick();
  expect(w.get('h1').text()).toBe(name);
  expect(w.get('[role="status"]').text()).toBe('Read only');
  expect(w.findAll('button.primary')).toHaveLength(1);
  activate(w.get('.primary').element);
  expect(primary.run).toHaveBeenCalledOnce();
  const more = w.get('[aria-expanded="false"]');
  activate(more.element);
  await nextTick();
  await nextTick();
  expect(more.attributes('aria-expanded')).toBe('true');
  expect(document.activeElement?.textContent?.trim()).toBe('Filter');
  await w.get('button[disabled]').trigger('click');
  expect(find.run).not.toHaveBeenCalled();
  await w.get('button[aria-expanded]').trigger('keydown', { key: 'Escape' });
  expect(document.activeElement).toBe(more.element);
  expect(more.attributes('aria-expanded')).toBe('false');
  activate(more.element);
  await nextTick();
  await nextTick();
  activate(document.activeElement!);
  expect(filter.run).toHaveBeenCalledOnce();
  expect(document.activeElement).toBe(more.element);
  await w.setProps({ actions: [{ ...find, disabled: true }] });
  (w.get('.primary').element as HTMLButtonElement).focus();
  await more.trigger('click');
  await nextTick();
  expect(document.activeElement).toBe(more.element);
  await more.trigger('keydown', { key: 'Escape' });
  await w.setProps({ actions: [{ ...find, disabled: true }, filter] });
  resize(1200);
  await nextTick();
  await nextTick();
  expect(w.find('[aria-expanded]').exists()).toBe(false);
  expect(w.findAll('button').map((button) => button.text())).toEqual(['Find', 'Filter', 'Save a copy']);
  expect(document.activeElement?.textContent?.trim()).toBe('Filter');
});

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
