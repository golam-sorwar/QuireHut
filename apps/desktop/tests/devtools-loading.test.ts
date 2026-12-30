import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { nextTick } from 'vue';

const loaded = vi.hoisted(() => [] as string[]);
const note = vi.hoisted(() => (name: string) => async (real: () => Promise<unknown>) => {
  loaded.push(name);
  return (await real()) as object;
});
vi.mock('@/components/studio/JsonStudio.vue', note('json'));
vi.mock('@/components/devtools/TextTransformWorkspace.vue', note('text'));
vi.mock('@/components/devtools/UtilitiesWorkspace.vue', note('utilities'));
vi.mock('@/components/devtools/DiagnosticsWorkspace.vue', note('diagnostics'));
vi.mock('@/components/devtools/DesignWorkspace.vue', note('design'));
vi.mock('@/components/devtools/CodesWorkspace.vue', note('codes'));
vi.mock('@/views/EmailSandboxView.vue', note('email'));
vi.mock('@/lib/devtools', note('helpers'));

/** The application right after its start: nothing has been loaded yet. */
async function fresh() {
  vi.resetModules();
  loaded.length = 0;
  const { default: DevToolsView } = await import('@/views/DevToolsView.vue');
  const { loaders } = await import('@/lib/devtools/parts');
  const { unsaved } = await import('@/lib/store');
  return { DevToolsView, loaders, unsaved };
}
const tools = () => loaded.filter((name) => name !== 'helpers');
/** A loader that waits until the test lets it go on. */
function held<T>(real: () => Promise<T>) {
  let go = () => {};
  const gate = new Promise<void>((resolve) => (go = resolve));
  return { go, load: () => gate.then(real) };
}

afterEach(() => {
  vi.useRealTimers();
  document.body.innerHTML = '';
});

describe('loading Developer Tools', () => {
  it('loads only the chosen tool when the view opens, and each other one when it is chosen', async () => {
    const { DevToolsView } = await fresh();
    expect(loaded).toEqual([]);
    const w = mount(DevToolsView, { props: { initialTool: 'codes' } });
    await vi.waitFor(() => expect(w.find('[data-testid="load-example-btn"]').exists()).toBe(true));
    expect(tools()).toEqual(['codes']);
    await w.get('[data-testid="tool-tab-design"]').trigger('click');
    await vi.waitFor(() => expect(w.find('[data-testid="mode-tab-contrast"]').exists()).toBe(true));
    expect(tools()).toEqual(['codes', 'design']);
    await w.get('[data-testid="tool-tab-codes"]').trigger('click');
    expect(w.find('[data-testid="mode-tab-contrast"]').exists()).toBe(false);
    expect(tools()).toEqual(['codes', 'design']);
    w.unmount();
  });

  it('opens every tool that was not loaded before', async () => {
    const { DevToolsView } = await fresh();
    for (const tool of [
      'structured',
      'codegen',
      'text',
      'utilities',
      'logs-env',
      'http-jwt',
      'design',
      'codes',
      'email',
    ] as const) {
      const w = mount(DevToolsView, { props: { initialTool: tool } });
      await vi.waitFor(() => expect(w.find('#devtool-panel #devtool-title').exists(), tool).toBe(true));
      expect(w.find('[data-testid="tool-retry"]').exists()).toBe(false);
      w.unmount();
    }
  });

  it('keeps the earlier tool and its text on screen until the next one is there', async () => {
    const { DevToolsView, loaders, unsaved } = await fresh();
    const w = mount(DevToolsView, { props: { id: 'late', initialTool: 'text' } });
    await vi.waitFor(() => expect(w.find('#u03-input').exists()).toBe(true));
    await w.get('#u03-input').setValue('keep me');
    const slow = held(loaders.utilities);
    vi.spyOn(loaders, 'utilities').mockImplementation(slow.load);
    vi.useFakeTimers();
    await w.get('[data-testid="tool-tab-utilities"]').trigger('click');
    expect(w.get('[data-testid="tool-tab-utilities"]').attributes('aria-selected')).toBe('true');
    expect((w.get('#u03-input').element as HTMLTextAreaElement).value).toBe('keep me');
    expect(w.get('#u03-input').element.closest('[inert]')).not.toBeNull();
    expect(w.find('[role="status"].muted').exists()).toBe(false);
    await vi.advanceTimersByTimeAsync(250);
    expect(w.get('#devtool-panel').text()).toContain('Opening Dev Utilities…');
    vi.useRealTimers();
    slow.go();
    await vi.waitFor(() => expect(w.find('#u04-input').exists()).toBe(true));
    expect(w.get('#u04-input').element.closest('[inert]')).toBeNull();
    expect(unsaved.get('late')!()).toBe(true);
    await w.get('[data-testid="tool-tab-text"]').trigger('click');
    expect((w.get('#u03-input').element as HTMLTextAreaElement).value).toBe('keep me');
    w.unmount();
  });

  it('says that a tool did not open, and opens it at the next try with the focus inside', async () => {
    const { DevToolsView, loaders, unsaved } = await fresh();
    const w = mount(DevToolsView, { props: { id: 'broken', initialTool: 'text' }, attachTo: document.body });
    await vi.waitFor(() => expect(w.find('#u03-input').exists()).toBe(true));
    await w.get('#u03-input').setValue('keep me');
    vi.spyOn(loaders, 'design').mockRejectedValueOnce(new TypeError('Failed to fetch dynamically imported module'));
    await w.get('[data-testid="tool-tab-design"]').trigger('click');
    await flushPromises();
    expect(w.get('#devtool-panel [role="alert"]').text()).toContain('Design & Web Helpers didn’t open.');
    expect(w.get('#devtool-title').text()).toBe('Design & Web Helpers');
    expect(unsaved.get('broken')!()).toBe(true);
    await w.get('[data-testid="tool-retry"]').trigger('click');
    await vi.waitFor(() => expect(w.find('[data-testid="mode-tab-contrast"]').exists()).toBe(true));
    await vi.waitFor(() => expect(w.get('#devtool-panel').element.contains(document.activeElement)).toBe(true));
    expect(w.find('[data-testid="tool-retry"]').exists()).toBe(false);
    await w.get('[data-testid="tool-tab-text"]').trigger('click');
    expect((w.get('#u03-input').element as HTMLTextAreaElement).value).toBe('keep me');
    w.unmount();
  });

  it('shows the last choice when an earlier one arrives late', async () => {
    const { DevToolsView, loaders } = await fresh();
    const slow = held(loaders.codes);
    vi.spyOn(loaders, 'codes').mockImplementation(slow.load);
    const w = mount(DevToolsView, { props: { initialTool: 'codes' } });
    await w.get('[data-testid="tool-tab-design"]').trigger('click');
    await vi.waitFor(() => expect(w.find('[data-testid="mode-tab-contrast"]').exists()).toBe(true));
    slow.go();
    await flushPromises();
    await nextTick();
    expect(w.find('[data-testid="mode-tab-contrast"]').exists()).toBe(true);
    expect(w.get('[data-testid="tool-tab-design"]').attributes('aria-selected')).toBe('true');
    w.unmount();
  });

  it('hands a time over to a tool that has to be loaded first', async () => {
    const { DevToolsView } = await fresh();
    const w = mount(DevToolsView, { props: { initialTool: 'http-jwt' } });
    await vi.waitFor(() => expect(w.find('[data-testid="load-example-btn"]').exists()).toBe(true));
    await w.get('[data-testid="load-example-btn"]').trigger('click');
    await w.get('.jwt-summary button').trigger('click');
    await vi.waitFor(() => expect(w.find('#u04-ts').exists()).toBe(true));
    await vi.waitFor(() => expect(w.get('[data-testid="preview-output"]').text()).toContain('2027-01-01'));
    w.unmount();
  });
});
