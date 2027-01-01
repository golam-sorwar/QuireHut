import { mount } from '@vue/test-utils';
import { expect, it } from 'vitest';
import type { CaptureSettings } from '@/bindings/CaptureSettings';
import CaptureSettingsSection from '@/capture/settings/CaptureSettingsSection.vue';
import { settings } from '@/lib/store';

const section = (patch: Partial<CaptureSettings> = {}, overlayByItself = true) =>
  mount(CaptureSettingsSection, { props: { modelValue: { ...settings.capture, ...patch }, overlayByItself } });
const last = (w: ReturnType<typeof section>) => w.emitted('update:modelValue')!.at(-1)![0] as CaptureSettings;

it('has the overlay on by itself only where the system says so, and keeps a choice', async () => {
  const mac = section();
  expect(mac.findAll('button[role="switch"]')[0]!.attributes('aria-checked')).toBe('true');
  await mac.findAll('button[role="switch"]')[0]!.trigger('click');
  expect(last(mac).native).toBe('off');

  const other = section({}, false);
  expect(other.findAll('button[role="switch"]')[0]!.attributes('aria-checked')).toBe('false');
  expect(other.text()).toContain('Not tested on this system yet');
  await other.findAll('button[role="switch"]')[0]!.trigger('click');
  expect(last(other).native).toBe('on');
  expect(section({ native: 'on' }, false).findAll('button[role="switch"]')[0]!.attributes('aria-checked')).toBe('true');
});

it('changes the card and keeps its time between 2 and 30 seconds', async () => {
  const w = section();
  await w.findAll('button[role="switch"]')[1]!.trigger('click');
  expect(last(w).card).toBe(false);
  await w.get('[role="radiogroup"][aria-label="Card corner"]').findAll('button[role="radio"]')[0]!.trigger('click');
  expect(last(w).cardCorner).toBe('top-left');
  const seconds = w.get('input[aria-label="Card time in seconds"]');
  for (const [typed, kept] of [
    ['120', 30],
    ['0', 2],
    ['', settings.capture.cardSeconds],
  ] as const) {
    await seconds.setValue(typed);
    expect(last(w).cardSeconds).toBe(kept);
  }
});
