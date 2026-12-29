import { mount } from '@vue/test-utils';
import { expect, it } from 'vitest';
import OfflineFrame from '@/components/OfflineFrame.vue';
import { htmlPreviewDocument, sanitizeInertMarkup } from '@/lib/devtools';

it('keeps script and navigation permissions out of both preview modes', async () => {
  const view = mount(OfflineFrame, {
    props: { html: htmlPreviewDocument('Sample'), title: 'Preview' },
    attrs: { sandbox: 'allow-scripts allow-popups', src: 'https://example.test', srcdoc: '<p>Replaced</p>' },
  });
  const frame = view.get('iframe');
  expect(frame.attributes('sandbox')).toBe('');
  expect(frame.attributes('src')).toBeUndefined();
  expect(frame.attributes('srcdoc')).toContain("default-src 'none'");
  await view.setProps({ html: htmlPreviewDocument('<html><title>Before</title><head></head><body>After</body></html>') });
  const guarded = frame.attributes('srcdoc')!;
  expect(guarded.indexOf("default-src 'none'")).toBeGreaterThan(0);
  expect(guarded.indexOf("default-src 'none'")).toBeLessThan(guarded.indexOf('<title>'));
  await view.setProps({ measureMail: true });
  expect(frame.attributes('sandbox')).toBe('allow-same-origin');
  expect(frame.attributes('tabindex')).toBe('-1');
  await view.setProps({ html: '<p>Missing policy</p>' });
  expect(frame.attributes('srcdoc')).toBe('');
  view.unmount();
});

it('keeps offline previews from navigating their own frame', () => {
  for (const address of ['../project', '/local', 'mailto:test@example.test', 'tel:123', 'data:image/png;base64,AAAA']) {
    const raw = `<a href="${address}">Link</a><svg><a xlink:href="${address}">SVG</a></svg>`;
    const { html, blockedRemoteRefs } = sanitizeInertMarkup(raw);
    expect(html).not.toContain(address);
    expect(blockedRemoteRefs).toBe(2);
  }
  const { html } = sanitizeInertMarkup(
    '<a href="#section" ping="/trace">Jump</a><form action="/save"><button formaction="/go">Go</button></form>',
  );
  expect(html).toContain('href="#section"');
  expect(html).not.toMatch(/\s(?:ping|action|formaction)=/);
});
