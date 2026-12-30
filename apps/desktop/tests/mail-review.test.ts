import { mount } from '@vue/test-utils';
import { describe, expect, it, vi } from 'vitest';
import MailParts from '@/components/MailParts.vue';
import { MAX_EMAIL_HTML_SOURCE } from '@/lib/emailSandbox';
import { mailParts } from '@/lib/mailParts';
import { reviewMail, senderReports } from '@/lib/mailReview';

const review = (html: string, text = 'Same') =>
  reviewMail({
    html,
    text,
    validation: [],
    attachments: [
      { index: 0, inline: true, filename: 'logo.png', contentId: 'logo@demo', contentType: 'image/png', size: 20 },
      { index: 1, inline: false, filename: 'bill.pdf', contentId: 'bill', contentType: 'application/pdf', size: 10 },
    ],
  });

describe('offline HTML review', () => {
  it('matches ordinary markup without counting comments, scripts, styles or quoted attributes as content', () => {
    const found = review(
      `<title>Subject</title><style>p { background: url(https://a.test) }</style>
      <!-- <img> --><p title="A > B">Caf&eacute; &amp; <em>tea</em>.</p>
      <script>const s = '<a href="">'</script><a href="#last%20line">Go</a>
      <img src="cID:%3CLogo%40demo%3E"><img src=https://a.test/?a=1>
      <a name="last line"></a>`,
      'Café & tea.\r\nGo',
    );
    expect(found).toMatchObject({ links: 1, images: 2, issues: [], incomplete: false, diff: [] });
    expect(found.summary).toContain('match');
  });

  it('isolates a changed word between long matching passages and detects an unclosed link', () => {
    const intro = 'First '.repeat(400);
    const footer = ' Last'.repeat(400);
    const found = review(`${intro}<a href="https://a.test/">Friday${footer}`, `${intro}Monday${footer}`);
    expect(found.incomplete).toBe(true);
    expect(
      found.diff
        .filter((part) => part.kind !== 'same')
        .map((part) => part.text)
        .sort(),
    ).toEqual(['Friday', 'Monday']);
  });

  it('keeps line numbers for invalid, empty and incomplete references and checks the attachment type', () => {
    const found = review(`<a href="javascript:alert(0)">bad</a>
<img data-src="cid:logo@demo"><img src="cid:bill">
<a href="https://[">bad</a><a href="">empty</a>
<a href="#%ZZ">bad</a><a href="/path">relative</a>
<img src="missing`);
    expect(found.incomplete).toBe(true);
    expect(found.issues.map((i) => [i.line, i.reason])).toEqual([
      [1, 'Relative, invalid or unsupported link'],
      [2, 'Missing image source'],
      [2, 'Embedded part is not labelled as an image'],
      [3, 'Malformed web address'],
      [3, 'Missing link address'],
      [4, 'Malformed anchor'],
      [4, 'Relative, invalid or unsupported link'],
      [5, 'Image tag is incomplete'],
    ]);
  });

  it('never compares a missing part or claims an oversized common prefix is a match', () => {
    expect(review('').summary).toContain('No HTML');
    expect(review('<p>Hello</p>', '').summary).toContain('No plain-text');
    const long = 'a'.repeat(MAX_EMAIL_HTML_SOURCE);
    expect(review(long + 'x', long)).toMatchObject({ partial: true, diff: [], summary: expect.stringContaining('Too long') });
    expect(review(long, long + 'x').summary).toContain('Too long');
    const many = review('<img>'.repeat(501));
    expect(many.limited).toBe(true);
    expect(many.issues).toHaveLength(500);
  });
});

it('distinguishes conflicting claims, missing reports and an unverified signature', () => {
  const rows = senderReports([
    { name: 'Received-SPF', value: 'pass (test)' },
    { name: 'Authentication-Results', value: 'example.test; SPF = fail smtp.mailfrom=test; dkim=passage' },
    { name: 'DKIM-Signature', value: 'v=1; d=example.test' },
    { name: 'X-Fake', value: 'dmarc=pass' },
  ]);
  expect(rows.map((row) => row.result)).toEqual(['pass, fail', 'signature only', 'not reported']);
});

const raw = `Content-Type: multipart/mixed; boundary="outer"

--outer
Content-Type: multipart/alternative; boundary="inner"

--inner
Content-Type: text/plain

Hello
--inner
Content-Type: text/html

<p>Hello</p>
--inner--
--outer
Content-Type: image/png
Content-Transfer-Encoding: base64
Content-Disposition: inline

AAAA
--outer--`;

it('keeps the order and nesting of MIME parts and marks an unfinished boundary', () => {
  const tree = mailParts(raw);
  expect(tree.partial).toBe(false);
  expect(tree.rows.map((part) => [part.path, part.type])).toEqual([
    ['1', 'multipart/mixed'],
    ['1.1', 'multipart/alternative'],
    ['1.1.1', 'text/plain'],
    ['1.1.2', 'text/html'],
    ['1.2', 'image/png'],
  ]);
  expect(tree.rows.at(-1)).toMatchObject({ disposition: 'inline', encoding: 'base64' });
  expect(mailParts(raw.slice(0, raw.lastIndexOf('--outer--'))).partial).toBe(true);
});

it('stops reading the MIME outline when it takes too long or the message changes', async () => {
  vi.useFakeTimers();
  const terminate = vi.fn();
  vi.stubGlobal(
    'Worker',
    class {
      onmessage?: (event: { data: ReturnType<typeof mailParts> }) => void;
      postMessage(source: string) {
        if (source === raw) this.onmessage?.({ data: mailParts(source) });
      }
      terminate = terminate;
    },
  );
  try {
    const w = mount(MailParts, { props: { raw } });
    expect(w.text()).toContain('1.1.2 text/html');
    expect(w.text()).not.toContain('AAAA');
    await w.setProps({ raw: 'another message' });
    expect(w.text()).not.toContain('1.1.2 text/html');
    terminate.mockClear();
    await vi.advanceTimersByTimeAsync(2000);
    expect(terminate).toHaveBeenCalled();
    expect(w.text()).toContain('Could not read');
    await w.setProps({ raw: 'x'.repeat(1_000_001) });
    expect(w.text()).toContain('Too large');
    w.unmount();
  } finally {
    vi.unstubAllGlobals();
    vi.useRealTimers();
  }
});
