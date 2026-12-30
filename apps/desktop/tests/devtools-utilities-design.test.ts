import { mount } from '@vue/test-utils';
import { describe, expect, it } from 'vitest';
import UtilitiesWorkspace from '@/components/devtools/UtilitiesWorkspace.vue';
import DesignWorkspace from '@/components/devtools/DesignWorkspace.vue';
import { testRegexBounded, explainRegex, regexAssertions } from '@/lib/regex';
import { builderStateToCron, computeCronNextRuns, cronToBuilderState, convertInteger } from '@/lib/devtools/utilities';
import { evaluateContrastAlpha, inspectSvg } from '@/lib/devtools/design';

describe('Dev Utilities', () => {
  it('round trips a large integer through each base without rounding or ignoring invalid digits', () => {
    const id = '340282366920938463463374607431768211455';
    const result = convertInteger(id, 10);
    expect(result.ok && result.values[16]).toBe('ffffffffffffffffffffffffffffffff');
    if (!result.ok) throw new Error(result.error);
    for (const base of [2, 8, 10, 16] as const) {
      const roundTrip = convertInteger(result.values[base], base);
      expect(roundTrip.ok && roundTrip.values[10]).toBe(id);
    }
    const negative = convertInteger('-0xFF', 16);
    expect(negative.ok && negative.values[8]).toBe('-377');
    for (const bad of ['1.2', '1e3', '+', '1'.repeat(4097)]) expect(convertInteger(bad, 10).ok).toBe(false);
  });

  it('shows invalid digits and blocks copying stale conversions from the number bases tab', async () => {
    const w = mount(UtilitiesWorkspace, { props: { activeMode: 'regex' } });
    await w.get('[data-testid="mode-tab-bases"]').trigger('click');
    await w.get('[aria-label="Input base"]').setValue('2');
    await w.get('#u04-integer').setValue('101');
    expect(w.get('[data-testid="preview-output"]').text()).toContain('Decimal: 5');
    await w.get('#u04-integer').setValue('102');
    expect(w.get('[role="alert"]').text()).toContain('“2” at position 3');
    expect(w.get('[data-testid="copy-output-btn"]').attributes('disabled')).toBeDefined();
    w.unmount();
  });

  it('keeps absent named groups distinct from empty ones and previews named replacements', () => {
    const found = testRegexBounded('(?<id>\\d+)(?<suffix>x)?(?<end>)', '12x 13', 'g', 200, '[$<id>]');
    expect(found.matches[1]?.named).toEqual({ id: '13', suffix: undefined, end: '' });
    expect(found.replacement).toBe('[12] [13]');
    expect(regexAssertions(found, '2', '12x')).toContain('2 of 2 passed');
    expect(regexAssertions(found, '0', '')).toContain('Fail');
    expect(regexAssertions(testRegexBounded('.', 'abc', 'g', 1), '1', '')).toContain('Incomplete');
  });

  it('explains common tokens without treating escaped literals and character classes as groups', () => {
    const notes = explainRegex('^\\((?<id>\\d+)[()?]$', 'gi');
    expect(notes).toContain('named group id');
    expect(notes).toContain('digit');
    expect(notes).toContain('ignore case');
    expect(notes).not.toContain('optional');
  });

  it('steps through seconds strictly after the reference, and keeps five-field schedules on the minute', () => {
    const from = Date.parse('2026-01-31T23:59:45.333Z');
    const r = computeCronNextRuns('*/15 * * * feb *', from, 'UTC', 2);
    expect(r.ok && r.runs.map((x) => x.utcIso)).toEqual(['2026-02-01T00:00:00.000Z', '2026-02-01T00:00:15.000Z']);
    const five = computeCronNextRuns('* * * feb *', from, 'UTC', 1);
    expect(five.ok && five.runs[0]?.ms).toBe(Date.parse('2026-02-01T00:00Z'));
    expect(computeCronNextRuns('60 * * * * *').ok).toBe(false);
    expect(computeCronNextRuns('* * * * * *', from, 'UTC', 10000).ok).toBe(false);
    expect(builderStateToCron(cronToBuilderState('*/5 * * * * *')!)).toBe('*/5 * * * * *');
  });

  it('lists both offsets of a repeated time and skips a missing hour', () => {
    const fall = computeCronNextRuns('10 30 1 * * *', Date.parse('2025-11-02T04:00Z'), 'America/New_York', 2);
    expect(fall.ok && fall.runs.map((x) => x.offsetLabel)).toEqual(['UTC-04:00', 'UTC-05:00']);
    expect(fall.ok && fall.note).toMatch(/repeat/i);
    const spring = computeCronNextRuns('10 30 2 * * *', Date.parse('2025-03-09T05:00Z'), 'America/New_York', 1);
    expect(spring.ok && spring.runs[0]?.utcIso).toBe('2025-03-10T06:30:10.000Z');
  });

  it('switches the builder and result labels together when seconds are added or removed', async () => {
    const w = mount(UtilitiesWorkspace, { props: { activeMode: 'cron' } });
    await w.get('#u04-cron').setValue('*/10 * * * * *');
    expect(w.get('[data-testid="preview-output"]').text()).toContain('Second: */10 | Minute: *');
    await w.get('#u04-cron').setValue('0 9 * * *');
    await w.get('.cron-grid input').setValue('1');
    expect(w.get<HTMLInputElement>('#u04-cron').element.value).toBe('1 9 * * *');
    w.unmount();
  });
});

describe('Design & Web Helpers', () => {
  it('only suggests foreground colors that meet AA when rounded to hex', () => {
    const suggested = evaluateContrastAlpha('#888', '#888')!.suggestion!;
    expect(evaluateContrastAlpha(suggested, '#888')?.aaNormal).toBe(true);
    expect(evaluateContrastAlpha('#fff', 'transparent', 'transparent')).toBeNull();
    expect(evaluateContrastAlpha('rgb(.. 0 0)', '#fff')).toBeNull();
  });

  it('compares multiple foregrounds with blended backgrounds and disables incomplete exports', async () => {
    const w = mount(DesignWorkspace);
    await w.get('[aria-label="Contrast matrix"]').setValue(true);
    await w.get('[aria-label="Foreground colors"]').setValue('#000\n#fff');
    await w.get('[aria-label="Background colors"]').setValue('transparent\n#000');
    expect(w.findAll('tbody td').map((td) => td.text())).toEqual(['21.00:1 AAA', '1.00:1 Fail', '1.00:1 Fail', '21.00:1 AAA']);
    await w.get('[aria-label="Background colors"]').setValue('invalid');
    expect(w.get('[data-testid="copy-output-btn"]').attributes('disabled')).toBeDefined();
    w.unmount();
  });

  it('exports normalized sRGB design tokens with alpha and retains CSS as the default', async () => {
    const w = mount(DesignWorkspace);
    await w.get('[data-testid="mode-tab-color"]').trigger('click');
    await w.get('.design-form input').setValue('#ff000080');
    expect(w.get('pre').text()).toContain('--brand-100');
    await w.get('[aria-label="Palette format"]').setValue('tokens');
    const tokens = JSON.parse(w.get('pre').text());
    expect(tokens.brand.base.$value).toEqual({ colorSpace: 'srgb', components: [1, 0, 0], alpha: 128 / 255 });
    expect(tokens.brand['100'].$type).toBe('color');
    w.unmount();
  });

  it('inspects SVG as data, never placing pasted elements, handlers or external URLs in the preview', async () => {
    const w = mount(DesignWorkspace);
    await w.get('[data-testid="mode-tab-svg"]').trigger('click');
    await w
      .get('textarea')
      .setValue(
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 20 20" onload="bad()"><path/><image href="https://example.test/x"/><script>bad()</script></svg>',
      );
    const report = w.get('pre').text();
    expect(report).toContain('viewBox: 0 0 20 20');
    expect(report).toContain('Paths: 1');
    expect(report).toContain('Scripts: 1');
    expect(report).toContain('Event handlers: 1');
    expect(report).toContain('External references: 1');
    expect(report).not.toMatch(/bad\(|example.test/);
    expect(w.find('iframe, script, image, [onload]').exists()).toBe(false);
    expect(inspectSvg('<!DOCTYPE svg><svg/>').ok).toBe(false);
    expect(inspectSvg('<html/>').ok).toBe(false);
    expect(inspectSvg('<svg>' + 'x'.repeat(500000) + '</svg>').ok).toBe(false);
    w.unmount();
  });
});
