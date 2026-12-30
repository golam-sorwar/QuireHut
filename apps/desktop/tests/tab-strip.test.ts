import { mount } from '@vue/test-utils';
import { describe, expect, it } from 'vitest';
import { defineComponent, ref } from 'vue';
import TabStrip, { type TabOption } from '@/components/work/TabStrip.vue';

const items: readonly TabOption<'alpha' | 'beta' | 'gamma' | 'delta'>[] = [
  { value: 'alpha', label: 'Alpha', id: 'tab-alpha', controls: 'panel-alpha' },
  { value: 'beta', label: 'Beta', id: 'tab-beta', controls: 'panel-beta', disabled: true },
  { value: 'gamma', label: 'Gamma', id: 'tab-gamma', controls: 'panel-gamma', badge: 3 },
  { value: 'delta', label: 'Delta', id: 'tab-delta', controls: 'panel-delta' },
];

function mountHost(initial: 'alpha' | 'beta' | 'gamma' | 'delta' | '' = 'alpha') {
  const Host = defineComponent({
    components: { TabStrip },
    setup() {
      const active = ref(initial);
      return { active, items };
    },
    template: '<TabStrip v-model="active" label="Demo tabs" :items="items" />',
  });
  return mount(Host, { attachTo: document.body });
}

describe('TabStrip', () => {
  it('renders tablist/tab roles, aria-selected, aria-controls, ids, badges, and roving tabindex', () => {
    const w = mountHost('alpha');
    const list = w.get('[role="tablist"]');
    expect(list.attributes('aria-label')).toBe('Demo tabs');
    const tabs = w.findAll('[role="tab"]');
    expect(tabs).toHaveLength(4);
    expect(tabs[0]!.attributes('id')).toBe('tab-alpha');
    expect(tabs[0]!.attributes('aria-controls')).toBe('panel-alpha');
    expect(tabs[0]!.attributes('aria-selected')).toBe('true');
    expect(tabs[0]!.attributes('tabindex')).toBe('0');
    expect(tabs[0]!.attributes('aria-pressed')).toBeUndefined();
    expect(tabs[1]!.attributes('disabled')).toBeDefined();
    expect(tabs[1]!.attributes('aria-selected')).toBe('false');
    expect(tabs[1]!.attributes('tabindex')).toBe('-1');
    expect(tabs[2]!.text()).toContain('Gamma');
    expect(tabs[2]!.text()).toContain('3');
    expect(tabs[2]!.attributes('tabindex')).toBe('-1');
    w.unmount();
  });

  it('keeps the first enabled tab focusable when no tab is selected', () => {
    const w = mountHost('');
    const tabs = w.findAll('[role="tab"]');
    for (const tab of tabs) expect(tab.attributes('aria-selected')).toBe('false');
    expect(tabs[0]!.attributes('tabindex')).toBe('0');
    expect(tabs[2]!.attributes('tabindex')).toBe('-1');
    expect(tabs[3]!.attributes('tabindex')).toBe('-1');
    w.unmount();
  });

  it('does not steal modified or already handled keys from the surrounding workspace', async () => {
    const w = mountHost();
    try {
      const first = w.get<HTMLButtonElement>('[role="tab"]');
      first.element.focus();
      await first.trigger('keydown', { key: 'ArrowRight', altKey: true });
      await first.trigger('keydown', { key: 'End', ctrlKey: true });
      const event = new KeyboardEvent('keydown', { key: 'End', bubbles: true, cancelable: true });
      event.preventDefault();
      first.element.dispatchEvent(event);
      await w.vm.$nextTick();
      expect(document.activeElement).toBe(first.element);
      expect(first.attributes('aria-selected')).toBe('true');
    } finally {
      w.unmount();
    }
  });

  it('navigates with ArrowRight, ArrowLeft, Home, and End while skipping disabled tabs and moving focus', async () => {
    const w = mountHost('alpha');
    const tabs = w.findAll('[role="tab"]');
    (tabs[0]!.element as HTMLElement).focus();

    // ArrowRight skips disabled beta and lands on gamma
    await tabs[0]!.trigger('keydown', { key: 'ArrowRight' });
    expect(tabs[2]!.attributes('aria-selected')).toBe('true');
    expect(tabs[2]!.attributes('tabindex')).toBe('0');
    expect(tabs[0]!.attributes('tabindex')).toBe('-1');
    expect(document.activeElement).toBe(tabs[2]!.element);

    // End jumps to delta
    await tabs[2]!.trigger('keydown', { key: 'End' });
    expect(tabs[3]!.attributes('aria-selected')).toBe('true');
    expect(document.activeElement).toBe(tabs[3]!.element);

    // ArrowRight wraps around to alpha
    await tabs[3]!.trigger('keydown', { key: 'ArrowRight' });
    expect(tabs[0]!.attributes('aria-selected')).toBe('true');
    expect(document.activeElement).toBe(tabs[0]!.element);

    // ArrowLeft wraps backward to delta
    await tabs[0]!.trigger('keydown', { key: 'ArrowLeft' });
    expect(tabs[3]!.attributes('aria-selected')).toBe('true');
    expect(document.activeElement).toBe(tabs[3]!.element);

    // Home jumps to first enabled tab (alpha)
    await tabs[3]!.trigger('keydown', { key: 'Home' });
    expect(tabs[0]!.attributes('aria-selected')).toBe('true');
    expect(document.activeElement).toBe(tabs[0]!.element);
    w.unmount();
  });
});
