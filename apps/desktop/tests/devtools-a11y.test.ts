import { describe, expect, it } from 'vitest';
import { mount } from '@vue/test-utils';
import { nextTick } from 'vue';
import ModeBar from '@/components/devtools/ModeBar.vue';
import TextTransformWorkspace from '@/components/devtools/TextTransformWorkspace.vue';
import UtilitiesWorkspace from '@/components/devtools/UtilitiesWorkspace.vue';
import DiagnosticsWorkspace from '@/components/devtools/DiagnosticsWorkspace.vue';
import DesignWorkspace from '@/components/devtools/DesignWorkspace.vue';
import CodesWorkspace from '@/components/devtools/CodesWorkspace.vue';

const sampleModes = [
  { id: 'one', label: 'One', icon: 'code' as const, owner: 'text' as const, description: 'First mode' },
  { id: 'two', label: 'Two', icon: 'text' as const, owner: 'text' as const, description: 'Second mode' },
  { id: 'three', label: 'Three', icon: 'hash' as const, owner: 'text' as const, description: 'Third mode' },
];

describe('ModeBar keyboard navigation and compact More menu accessibility', () => {
  it('supports ArrowRight, ArrowLeft, Home, and End across tabs with roving tabindex', async () => {
    const w = mount(ModeBar, {
      props: { modes: sampleModes, active: 'one', label: 'Sample modes' },
      attachTo: document.body,
    });
    const tabs = w.findAll('[role="tab"]');
    expect(tabs[0]!.attributes('tabindex')).toBe('0');
    expect(tabs[1]!.attributes('tabindex')).toBe('-1');

    await tabs[0]!.trigger('keydown', { key: 'ArrowRight' });
    expect(w.emitted('select')?.[0]).toEqual(['two']);

    await tabs[0]!.trigger('keydown', { key: 'End' });
    expect(w.emitted('select')?.[1]).toEqual(['three']);

    await tabs[2]!.trigger('keydown', { key: 'Home' });
    expect(w.emitted('select')?.[2]).toEqual(['one']);

    await tabs[0]!.trigger('keydown', { key: 'ArrowLeft' });
    expect(w.emitted('select')?.[3]).toEqual(['three']);

    w.unmount();
  });

  it('moves focus into compact More menu, navigates with Arrow/Home/End, closes on Escape and outside click', async () => {
    const originalClientWidth = Object.getOwnPropertyDescriptor(HTMLElement.prototype, 'clientWidth');
    Object.defineProperty(HTMLElement.prototype, 'clientWidth', { configurable: true, get: () => 420 });
    try {
      const w = mount(ModeBar, {
        props: { modes: sampleModes, active: 'two', label: 'Compact modes' },
        attachTo: document.body,
      });
      await nextTick();

      const moreBtn = w.get('[data-testid="mode-more-btn"]');
      expect(moreBtn.attributes('aria-expanded')).toBe('false');
      const menuId = moreBtn.attributes('aria-controls');
      expect(menuId).toBeTruthy();

      await moreBtn.trigger('click');
      await nextTick();
      expect(moreBtn.attributes('aria-expanded')).toBe('true');

      const menu = w.get(`#${menuId}`);
      const items = menu.findAll('[role="menuitemradio"]');
      expect(items).toHaveLength(3);
      // Focus lands on the currently checked item ('two')
      expect(document.activeElement).toBe(items[1]!.element);

      await menu.trigger('keydown', { key: 'ArrowDown' });
      expect(document.activeElement).toBe(items[2]!.element);

      await menu.trigger('keydown', { key: 'ArrowDown' });
      expect(document.activeElement).toBe(items[0]!.element);

      await menu.trigger('keydown', { key: 'End' });
      expect(document.activeElement).toBe(items[2]!.element);

      await menu.trigger('keydown', { key: 'Home' });
      expect(document.activeElement).toBe(items[0]!.element);

      // Escape closes menu and returns focus to More button
      await menu.trigger('keydown', { key: 'Escape' });
      await nextTick();
      expect(moreBtn.attributes('aria-expanded')).toBe('false');
      expect(document.activeElement).toBe(moreBtn.element);

      // Tab and Shift+Tab close the menu and synchronously return focus to the trigger instead of dropping to body
      for (const shiftKey of [false, true]) {
        await moreBtn.trigger('click');
        await nextTick();
        expect(moreBtn.attributes('aria-expanded')).toBe('true');
        const openMenu = w.get(`#${menuId}`);
        const activeItem = openMenu.findAll('[role="menuitemradio"]')[1]!;
        expect(document.activeElement).toBe(activeItem.element);
        const tabEvent = new KeyboardEvent('keydown', { key: 'Tab', shiftKey, bubbles: true, cancelable: true });
        activeItem.element.dispatchEvent(tabEvent);
        expect(tabEvent.defaultPrevented).toBe(true);
        expect(document.activeElement).toBe(moreBtn.element);
        expect(document.activeElement).not.toBe(document.body);
        await nextTick();
        expect(moreBtn.attributes('aria-expanded')).toBe('false');
        expect(document.activeElement).toBe(moreBtn.element);
      }

      // Outside pointerdown closes menu
      await moreBtn.trigger('click');
      await nextTick();
      expect(moreBtn.attributes('aria-expanded')).toBe('true');
      document.body.dispatchEvent(new Event('pointerdown', { bubbles: true }));
      await nextTick();
      expect(moreBtn.attributes('aria-expanded')).toBe('false');

      w.unmount();
    } finally {
      if (originalClientWidth) Object.defineProperty(HTMLElement.prototype, 'clientWidth', originalClientWidth);
      else delete (HTMLElement.prototype as { clientWidth?: number }).clientWidth;
    }
  });
});

describe('Non-API developer workspaces alert semantics and keyboard-scrollable outputs', () => {
  it('places role="alert" on the TextTransformWorkspace error container rather than the jump button', async () => {
    const w = mount(TextTransformWorkspace, {
      props: { activeMode: 'transform' },
    });
    await w.get('[data-testid="b64-decode-btn"]').trigger('click');
    await w.get('textarea').setValue('!!!not-valid-base64!!!');
    await nextTick();

    const errBtn = w.get('[data-testid="transform-error"]');
    expect(errBtn.attributes('role')).toBeUndefined();
    expect(errBtn.element.parentElement?.getAttribute('role')).toBe('alert');
    w.unmount();
  });

  it('ensures visible scrollable output <pre> elements are keyboard focusable (tabindex="0")', async () => {
    const util = mount(UtilitiesWorkspace, { props: { activeMode: 'uuid' } });
    for (const pre of util.findAll('pre:not(.sr):not([aria-hidden="true"])')) {
      expect(pre.attributes('tabindex')).toBe('0');
    }
    util.unmount();

    const diag = mount(DiagnosticsWorkspace, { props: { activeMode: 'jwt' } });
    for (const pre of diag.findAll('pre:not(.sr):not([aria-hidden="true"])')) {
      expect(pre.attributes('tabindex')).toBe('0');
    }
    diag.unmount();

    const design = mount(DesignWorkspace);
    for (const pre of design.findAll('pre:not(.sr):not([aria-hidden="true"])')) {
      expect(pre.attributes('tabindex')).toBe('0');
    }
    design.unmount();

    const codes = mount(CodesWorkspace);
    for (const pre of codes.findAll('pre:not(.sr):not([aria-hidden="true"])')) {
      expect(pre.attributes('tabindex')).toBe('0');
    }
    codes.unmount();
  });
});
