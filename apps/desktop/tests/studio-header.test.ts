import { mount } from '@vue/test-utils';
import { expect, it, vi } from 'vitest';
import StudioHeader from '@/components/work/StudioHeader.vue';

it('finds functions in any menu by keyboard, skips unavailable actions and returns focus', async () => {
  const run = vi.fn();
  const w = mount(StudioHeader, {
    attachTo: document.body,
    props: {
      kind: 'sheet',
      name: 'Orders',
      state: 'Read only',
      menus: {
        File: [{ label: 'Print', run }],
        View: [
          { label: 'Find', run },
          { label: 'Missing', run, disabled: true },
        ],
        Edit: [],
      },
    },
  });
  expect(w.findAll('button').map((x) => x.text())).toEqual(['File', 'View']);
  const button = w.get('button');
  await button.trigger('click');
  const input = w.get('input');
  await input.setValue('find');
  await input.trigger('keydown', { key: 'Enter' });
  expect(run).toHaveBeenCalledOnce();
  expect(w.find('input').exists()).toBe(false);
  await button.trigger('click');
  await w.get('input').trigger('keydown', { key: 'Escape' });
  expect(document.activeElement).toBe(button.element);
  w.unmount();
});
