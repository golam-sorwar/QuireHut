import { mount } from '@vue/test-utils';
import { expect, it } from 'vitest';
import RedactPanel from '@/capture/redact/RedactPanel.vue';
import { coveredAreas } from '@/capture/redact/redact';

const area = { x: 0.1, y: 0.2, w: 0.3, h: 0.1 };

it('reads only the covered areas from saved marks', () => {
  const marks = {
    operations: [
      { op: 'obscure', areas: [area, { x: 0, y: 0, w: 0, h: 1 }, { x: 'a' }] },
      { op: 'shape', areas: [area] },
      { op: 'obscure' },
    ],
  };
  expect(coveredAreas(marks)).toEqual([area]);
  expect(coveredAreas(null)).toEqual([]);
  expect(coveredAreas({ operations: 'no' })).toEqual([]);
});

it('leads to Mark and does not claim to search', async () => {
  const w = mount(RedactPanel, { props: { areas: [] } });
  await w.get('.cover-btn').trigger('click');
  expect(w.emitted('cover')).toHaveLength(1);
  expect(w.get('.cover-btn').text()).toBe('Cover private data');
  expect(w.text()).toContain('QuireHut does not look for them');
  expect(w.text()).toContain('Nothing is covered yet');
  expect(w.find('.danger-outline').exists()).toBe(false);
});

it('asks before it removes hidden parts for good', async () => {
  const w = mount(RedactPanel, { props: { areas: [area] } });
  expect(w.text()).toContain('1 area is covered');
  await w.get('.danger-outline').trigger('click');
  await w
    .findAll('[role="alertdialog"] button')
    .find((b) => b.text() === 'Cancel')!
    .trigger('click');
  expect(w.emitted('remove-permanently')).toBeUndefined();
  await w.get('.danger-outline').trigger('click');
  await w.get('.danger-fill').trigger('click');
  expect(w.emitted('remove-permanently')).toHaveLength(1);
});
