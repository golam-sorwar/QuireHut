import { mount } from '@vue/test-utils';
import { expect, it } from 'vitest';
import { apiFrame } from '@/components/devtools/api/frame';
import { DEV_TOOLS } from '@/lib/devtools/catalogue';
import { loadPart } from '@/lib/devtools/parts';
import { settings, unsaved } from '@/lib/store';
import DevToolsView from '@/views/DevToolsView.vue';

it('pins tools for this session without opening them or disturbing search, drafts or the main sidebar', async () => {
  await Promise.all([loadPart('text'), loadPart('utilities'), loadPart('api')]);
  const mainPins = [...settings.pins];
  const open = () =>
    mount(DevToolsView, { props: { initialTool: 'text' }, attachTo: document.body, global: { stubs: { ApiStudio: true } } });
  let w = open();
  const tools = () => w.findAll('.tool-list button').map((button) => button.attributes('id'));
  const original = DEV_TOOLS.map((tool) => `devtool-tab-${tool.id}`);
  const edit = () => w.get('button[title="Pin tools for this session"]').trigger('click');
  try {
    await w.get('#u03-input').setValue('Keep this draft');
    await edit();
    expect(w.get('.devtools-sidebar').text()).toContain('This session only');
    await w.get('#devtool-tab-text').trigger('keydown', { key: 'End' });
    const api = w.get('#devtool-tab-api');
    expect(document.activeElement).toBe(api.element);
    await api.trigger('click');
    expect(api.attributes('aria-pressed')).toBe('true');
    expect(document.activeElement).toBe(api.element);
    expect(w.classes()).not.toContain('api-focus');
    expect(w.findAll('.tool-list [tabindex="0"]')).toHaveLength(1);

    await w.get('#devtools-search').setValue('cron');
    expect(tools()).toEqual(['devtool-tab-utilities']);
    const utilities = w.get('#devtool-tab-utilities');
    expect(utilities.attributes('tabindex')).toBe('0');
    await utilities.trigger('click');
    await utilities.trigger('keydown', { key: 'Escape' });
    expect(document.activeElement).toBe(w.get('button[title="Pin tools for this session"]').element);
    expect(tools()).toEqual(['devtool-tab-utilities']);
    expect(w.get<HTMLTextAreaElement>('#u03-input').element.value).toBe('Keep this draft');
    expect(unsaved.get('devtools')?.()).toBe(true);
    await w.get('#devtools-search').setValue('');
    expect(tools()).toEqual([...original.slice(-2), ...original.slice(0, -2)]);
    expect(w.get('.tool-list [tabindex="0"]').attributes('id')).toBe('devtool-tab-text');
    await w.get('#devtool-tab-text').trigger('keydown', { key: 'Home' });
    expect(utilities.attributes('aria-selected')).toBe('true');
    expect(w.get('[data-testid="mode-tab-regex"]').attributes('aria-selected')).toBe('true');
    await utilities.trigger('keydown', { key: 'ArrowDown' });
    expect(w.classes()).toContain('api-focus');
    expect(apiFrame.value).toBe('devtools');

    w.unmount();
    expect(apiFrame.value).toBe('');
    w = open();
    await edit();
    for (const id of ['utilities', 'api']) {
      const button = w.get(`#devtool-tab-${id}`);
      expect(button.attributes('aria-pressed')).toBe('true');
      await button.trigger('click');
    }
    await w.get('button[title="Finish pinning tools"]').trigger('click');
    expect(w.findAll('.tool-list [role="tab"][tabindex="0"]')).toHaveLength(1);
    expect(tools()).toEqual(original);
    expect(settings.pins).toEqual(mainPins);
  } finally {
    w.unmount();
  }
});
