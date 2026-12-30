import { mount } from '@vue/test-utils';
import { describe, expect, it } from 'vitest';
import {
  DEFAULT_AFTER_CAPTURE,
  MAX_CARD_SECONDS,
  MAX_NAME_STEM_LENGTH,
  MIN_CARD_SECONDS,
  SAMPLE_CAPTURE_DATE,
  describeFolderError,
  formatCaptureFileName,
  liveNameExample,
  normaliseAfterSettings,
  sanitizeFileName,
  type CaptureAfterSettings,
} from '@/capture/settings/after';
import CaptureSettingsSection from '@/capture/settings/CaptureSettingsSection.vue';

function sampleSettings(overrides: Partial<CaptureAfterSettings> = {}): CaptureAfterSettings {
  return { ...DEFAULT_AFTER_CAPTURE, ...overrides };
}

describe('after-capture filename formatting and sanitisation', () => {
  it('replaces date, time, kind, and zero-padded number tokens cleanly', () => {
    const date = new Date(2026, 0, 7, 8, 5, 9);
    expect(
      formatCaptureFileName('{kind}-{date}-{time}-{number}', {
        date,
        kind: 'screenshot',
        number: 1,
        format: 'png',
      }),
    ).toBe('screenshot-2026-01-07-08-05-09-001.png');

    expect(
      formatCaptureFileName('{kind}_{number}_{date}', {
        date,
        kind: 'Recording',
        number: 42,
        format: 'jpeg',
      }),
    ).toBe('recording_042_2026-01-07.jpg');

    expect(
      formatCaptureFileName('{kind}-{number}', {
        date,
        kind: 'scroll',
        number: 1234,
        format: 'webp',
      }),
    ).toBe('scroll-1234.webp');
  });

  it('produces a deterministic live example preview', () => {
    expect(liveNameExample('capture-{date}-{time}', 'png')).toBe('capture-2026-04-15-14-05-09.png');
    expect(liveNameExample('{kind}-{number}', 'jpeg', 'text', SAMPLE_CAPTURE_DATE)).toBe('text-001.jpg');
    expect(liveNameExample('', 'webp')).toBe('capture-2026-04-15-14-05-09.webp');
  });

  it('strips Windows-forbidden characters, control characters, and path separators', () => {
    expect(sanitizeFileName('a<b>c:d"e/f\\g|h?i*j')).toBe('abcdefghij');
    expect(sanitizeFileName('hello\u0000\u001f\u007fworld')).toBe('helloworld');
    expect(sanitizeFileName('../../etc/passwd')).toBe('....etcpasswd');
    expect(sanitizeFileName('   ...   ')).toBe('capture');
  });

  it('prefixes Windows reserved device names regardless of case', () => {
    for (const reserved of ['CON', 'prn', 'Aux', 'NUL', 'COM1', 'com9', 'LPT1', 'lpt9']) {
      const result = sanitizeFileName(reserved);
      expect(result).toBe(`_${reserved}`);
    }
    expect(sanitizeFileName('con.backup')).toBe('_con.backup');
  });

  it('trims trailing dots and spaces and caps stem length at 120 characters', () => {
    expect(sanitizeFileName('report. . .  ')).toBe('report');
    const longName = `${'a'.repeat(118)}.  ${'b'.repeat(40)}`;
    const cleaned = sanitizeFileName(longName);
    expect(cleaned.length).toBeLessThanOrEqual(MAX_NAME_STEM_LENGTH);
    expect(cleaned.endsWith('.')).toBe(false);
    expect(cleaned.endsWith(' ')).toBe(false);
  });

  it('never adds QuireHut branding in default or fallback filenames', () => {
    const samples = [
      DEFAULT_AFTER_CAPTURE.namePattern,
      sanitizeFileName(''),
      sanitizeFileName('CON'),
      formatCaptureFileName('', { date: SAMPLE_CAPTURE_DATE, kind: 'screenshot', number: 1, format: 'png' }),
      formatCaptureFileName('{kind}-{date}-{time}', { date: SAMPLE_CAPTURE_DATE, kind: 'text', number: 1, format: 'webp' }),
    ];
    for (const value of samples) {
      expect(value.toLowerCase()).not.toContain('quirehut');
    }
  });

  it('never overwrites existing filenames and compares case-insensitively', () => {
    const date = new Date(2026, 3, 15, 14, 5, 9);
    const first = formatCaptureFileName('shot-{date}', { date, kind: 'screenshot', number: 1, format: 'png' });
    expect(first).toBe('shot-2026-04-15.png');

    const second = formatCaptureFileName('shot-{date}', { date, kind: 'screenshot', number: 1, format: 'png' }, [
      'SHOT-2026-04-15.PNG',
    ]);
    expect(second).toBe('shot-2026-04-15 (2).png');

    const third = formatCaptureFileName(
      'shot-{date}',
      { date, kind: 'screenshot', number: 1, format: 'png' },
      new Set(['shot-2026-04-15.png', 'SHOT-2026-04-15 (2).PNG']),
    );
    expect(third).toBe('shot-2026-04-15 (3).png');
  });

  it('normalises out-of-range settings and drops path-like folder labels', () => {
    expect(normaliseAfterSettings({ cardSeconds: 1 }).cardSeconds).toBe(MIN_CARD_SECONDS);
    expect(normaliseAfterSettings({ cardSeconds: 99 }).cardSeconds).toBe(MAX_CARD_SECONDS);
    expect(normaliseAfterSettings({ cardSeconds: Number.NaN }).cardSeconds).toBe(DEFAULT_AFTER_CAPTURE.cardSeconds);
    expect(normaliseAfterSettings({ format: 'bmp' as never }).format).toBe('png');
    expect(normaliseAfterSettings({ cardCorner: 'middle' as never }).cardCorner).toBe('bottom-right');
    expect(normaliseAfterSettings({ folderLabel: '/Users/alex/Pictures' }).folderLabel).toBe('');
    expect(normaliseAfterSettings({ folderLabel: 'C:\\Users\\Alex\\Shots' }).folderLabel).toBe('');
    expect(normaliseAfterSettings({ folderLabel: 'Screenshots' }).folderLabel).toBe('Screenshots');
  });

  it('describes folder errors in plain words with next steps', () => {
    expect(describeFolderError('none')).toBe('');
    expect(describeFolderError('missing')).toMatch(/not be found/i);
    expect(describeFolderError('missing')).toMatch(/choose another folder/i);
    expect(describeFolderError('full')).toMatch(/free space/i);
    expect(describeFolderError('denied')).toMatch(/permission/i);
  });
});

describe('CaptureSettingsSection', () => {
  it('renders controls, updates toggles, and shows live filename preview', async () => {
    const wrapper = mount(CaptureSettingsSection, {
      props: { modelValue: sampleSettings() },
    });

    expect(wrapper.get('[data-testid="capture-name-example"]').text()).toBe('capture-2026-04-15-14-05-09.png');

    const copySwitch = wrapper.findAll('button[role="switch"]')[0]!;
    expect(copySwitch.attributes('aria-checked')).toBe('true');
    await copySwitch.trigger('click');
    const emittedCopy = wrapper.emitted('update:modelValue')?.[0]?.[0] as CaptureAfterSettings;
    expect(emittedCopy.copy).toBe(false);

    const patternInput = wrapper.get('input[aria-label="File name pattern"]');
    await patternInput.setValue('{kind}-{number}');
    const emittedPattern = wrapper.emitted('update:modelValue')?.[1]?.[0] as CaptureAfterSettings;
    expect(emittedPattern.namePattern).toBe('{kind}-{number}');

    await wrapper.setProps({ modelValue: sampleSettings({ namePattern: '{kind}-{number}', format: 'webp' }) });
    expect(wrapper.get('[data-testid="capture-name-example"]').text()).toBe('screenshot-001.webp');
  });

  it('updates format, card corner, and clamped card seconds', async () => {
    const wrapper = mount(CaptureSettingsSection, {
      props: { modelValue: sampleSettings() },
    });

    const formatGroup = wrapper.get('[role="radiogroup"][aria-label="Capture format"]');
    await formatGroup.findAll('button[role="radio"]')[1]!.trigger('click');
    expect((wrapper.emitted('update:modelValue')?.[0]?.[0] as CaptureAfterSettings).format).toBe('jpeg');

    const cornerGroup = wrapper.get('[role="radiogroup"][aria-label="Card corner"]');
    await cornerGroup.findAll('button[role="radio"]')[0]!.trigger('click');
    expect((wrapper.emitted('update:modelValue')?.[1]?.[0] as CaptureAfterSettings).cardCorner).toBe('top-left');

    const secondsInput = wrapper.get('input[aria-label="Card time in seconds"]');
    await secondsInput.setValue('120');
    expect((wrapper.emitted('update:modelValue')?.[2]?.[0] as CaptureAfterSettings).cardSeconds).toBe(MAX_CARD_SECONDS);
  });

  it('emits choose-folder, shows opaque status, and renders folder errors without paths', async () => {
    const wrapper = mount(CaptureSettingsSection, {
      props: {
        modelValue: sampleSettings({ folderChosen: true, folderLabel: 'Screenshots' }),
        folderStatus: 'ok',
      },
    });

    expect(wrapper.get('[data-testid="capture-folder-status"]').text()).toBe('Folder chosen: Screenshots');
    await wrapper.get('button.btn').trigger('click');
    expect(wrapper.emitted('choose-folder')).toHaveLength(1);

    await wrapper.setProps({
      modelValue: sampleSettings({ folderChosen: true, folderLabel: '/Users/secret/Pictures' }),
      folderStatus: 'ok',
    });
    expect(wrapper.text()).not.toContain('/Users/secret/Pictures');
    expect(wrapper.get('[data-testid="capture-folder-status"]').text()).toBe('Folder chosen');

    for (const status of ['missing', 'full', 'denied'] as const) {
      await wrapper.setProps({ folderStatus: status });
      const alert = wrapper.get('[data-testid="capture-folder-error"]');
      expect(alert.attributes('role')).toBe('alert');
      expect(alert.text()).toBe(describeFolderError(status));
    }
  });
});
