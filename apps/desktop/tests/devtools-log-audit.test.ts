import { mount } from '@vue/test-utils';
import { describe, expect, it, vi } from 'vitest';
import DiagnosticsWorkspace from '@/components/devtools/DiagnosticsWorkspace.vue';
import { filterLogEntries, logHistogram, parseLogEntries } from '@/lib/devtools/diagnostics';

const log = [
  '{"timestamp":"2026-01-01T08:00:00Z","service":"store","token":"hidden-one","message":"api"}',
  '{"timestamp":"2026-01-01T08:00:45Z","service":"api","token":"hidden-two","message":"store"}',
  '2026-01-01T08:02:30Z WARN timeout',
  'INFO missing time',
].join('\n');

describe('Log and environment reports', () => {
  it('filters on one JSONL field and buckets only timed events, including gaps', () => {
    const events = parseLogEntries(log);
    const found = filterLogEntries(events, {
      severity: 'ALL',
      query: 'api',
      field: 'service',
      caseSensitive: true,
      includeUntimed: true,
    });
    expect(found.matched.map((ev) => ev.id)).toEqual([2]);
    expect(logHistogram(events).bins.map((b) => b.count)).toEqual([2, 0, 1]);
    expect(logHistogram(events).untimed).toBe(1);
    expect(logHistogram(parseLogEntries('2001-01-01T00:00:00Z\n2026-04-21T00:00:00Z')).bins.length).toBeLessThanOrEqual(48);
  });

  it('keeps adjacent events and revealed values out of copied filtered logs', async () => {
    const copy = vi.spyOn(navigator.clipboard, 'writeText').mockResolvedValue();
    const w = mount(DiagnosticsWorkspace, { props: { activeMode: 'logs' } });
    try {
      await w.get('#u05-logs').setValue(log);
      await w.get('[aria-label="JSONL field"]').setValue('service');
      await w.get('[aria-label="Filter logs"]').setValue('api');
      const info = w.get('[data-testid="log-inspector"]').text();
      expect(info).toContain('timeout');
      expect(info).toContain('service');
      expect(info).not.toContain('hidden-');
      await w
        .findAll('button')
        .find((b) => b.text() === 'Options')!
        .trigger('click');
      await w.get('.dt-options input[type="text"]').setValue('timestamp,service');
      expect(w.get('[data-testid="log-inspector"]').text()).not.toContain('08:00:45');
      await w.get('.dt-options input[type="text"]').setValue('');
      await w.get('[data-testid="env-reveal-checkbox"]').setValue(true);
      await w.get('[data-testid="copy-output-btn"]').trigger('click');
      const text = copy.mock.calls.at(-1)?.[0];
      expect(text).toContain('08:00:45');
      expect(text).not.toMatch(/hidden-|08:00:00|timeout/);
    } finally {
      copy.mockRestore();
      w.unmount();
    }
  });

  it('audits three settings sources using only key names and status even after a local reveal', async () => {
    const copy = vi.spyOn(navigator.clipboard, 'writeText').mockResolvedValue();
    const w = mount(DiagnosticsWorkspace, { props: { activeMode: 'env-compare' } });
    try {
      await w.get('#u05-left').setValue('TOKEN=hidden-one\nPORT=8080');
      await w.get('#u05-right').setValue('TOKEN=hidden-two\nPORT=8080');
      await w.get('[data-testid="env-reveal-checkbox"]').setValue(true);
      await w.get('[data-testid="env-audit"]').trigger('click');
      await w.get('[aria-label="Environment 3"]').setValue('TOKEN=hidden-three\nREGION=local');
      expect(w.get('table').text()).not.toMatch(/hidden-|8080|local/);
      await w.get('[data-testid="copy-output-btn"]').trigger('click');
      const report = copy.mock.calls.at(-1)?.[0];
      expect(report).toMatch(/TOKEN.*changed.*changed/);
      expect(report).toMatch(/PORT.*same.*missing/);
      expect(report).not.toMatch(/hidden-|8080|local/);
      await w.get('[aria-label="Environment 3"]').setValue('invalid key=hidden-value');
      expect(w.get('[role="alert"]').text()).not.toContain('hidden-value');
      expect(w.get('[data-testid="copy-output-btn"]').attributes('disabled')).toBeDefined();
      await w.get('[data-testid="env-audit"]').trigger('click');
      await w
        .findAll('button')
        .find((b) => b.text() === 'Changed')!
        .trigger('click');
      await w.get('[data-testid="copy-output-btn"]').trigger('click');
      expect(copy.mock.calls.at(-1)?.[0]).not.toMatch(/PORT|hidden-/);
    } finally {
      copy.mockRestore();
      w.unmount();
    }
  });
});
