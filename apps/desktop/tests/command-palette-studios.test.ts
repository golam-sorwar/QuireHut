import { afterEach, describe, expect, it } from 'vitest';
import { enableAutoUnmount, mount } from '@vue/test-utils';
import { nextTick } from 'vue';
import CommandPalette from '@/components/CommandPalette.vue';
import StudioHeader from '@/components/work/StudioHeader.vue';
import { findAnything } from '@/lib/search';
import { activeId, palette, tabs } from '@/lib/store';

enableAutoUnmount(afterEach);

afterEach(() => {
  palette.value = false;
  tabs.splice(1);
  activeId.value = 'home';
});

function toolIds(query: string) {
  return findAnything(query).rows.flatMap((row) => ('tool' in row ? [row.tool.id] : []));
}

describe('Command Palette registration for Notes & Reminders and Document Studio', () => {
  it('finds an available studio command by its menu and never bypasses a disabled parent', async () => {
    let calls = 0;
    const action = { label: 'Insert totals', run: () => calls++ };
    mount(StudioHeader, {
      props: {
        kind: 'sheet',
        name: 'Report',
        state: 'Saved',
        menus: {
          Data: [action, { label: 'Restricted', disabled: true, items: [{ ...action, label: 'Insert private totals' }] }],
        },
      },
    });
    palette.value = true;
    const wrapper = mount(CommandPalette, { global: { stubs: { teleport: true } } });
    const input = wrapper.get('input[type="search"], input');
    await input.setValue('data totals');
    expect(wrapper.text()).toContain('Insert totals');
    expect(wrapper.text()).not.toContain('Insert private totals');
    await input.trigger('keydown', { key: 'Enter' });
    expect(calls).toBe(1);
  });

  it('finds Document Studio and Notes & Reminders by name, alias, and plain intent', () => {
    expect(toolIds('Document Studio')[0]).toBe('document-studio');
    expect(toolIds('read word document')).toContain('document-studio');
    expect(toolIds('read word document')).toContain('office-to-pdf');
    expect(toolIds('edit docx')[0]).toBe('document-studio');

    expect(toolIds('Notes & Reminders')[0]).toBe('notes');
    expect(toolIds('new note')[0]).toBe('notes');
    expect(toolIds('set reminder')[0]).toBe('notes');
    expect(toolIds('notebook')[0]).toBe('notes');
  });

  it('keeps main search-intent entries intact', () => {
    expect(toolIds('fill pdf form')).toContain('fill-form');
    expect(toolIds('pdf to images')).toContain('pdf-to-jpg');
    expect(toolIds('bank statements')).toContain('pdf-to-excel');
    expect(toolIds('remove duplicates')).toContain('data-studio');
    expect(toolIds('remove exif from photo')).toContain('image-privacy');
    expect(toolIds('passport photo')).toContain('resize-image');
  });

  it('never routes Command Palette queries to browser web search', async () => {
    for (const q of ['https://example.com', 'search the web for cats', 'weather in dublin', 'notes', 'document studio']) {
      const ids = toolIds(q);
      expect(ids).not.toContain('browser');
      expect(ids.every((id) => !id.includes('web-search'))).toBe(true);
    }

    palette.value = true;
    const wrapper = mount(CommandPalette, { global: { stubs: { teleport: true } } });
    const input = wrapper.get('input[type="search"], input');
    await input.setValue('Document Studio');
    await nextTick();
    expect(wrapper.text()).toContain('Document Studio');
    expect(wrapper.text().toLowerCase()).not.toContain('web search');

    await input.setValue('Notes & Reminders');
    await nextTick();
    expect(wrapper.text()).toContain('Notes & Reminders');
    expect(wrapper.text().toLowerCase()).not.toContain('web search');
  });
});
