import { enableAutoUnmount, mount, flushPromises } from '@vue/test-utils';
import { afterEach, expect, it, vi } from 'vitest';
import type { CareFolder } from '@/bindings/CareFolder';
import type { SystemCareContext } from '@/lib/system-care/contract';
import SensitiveNames from '@/components/system-care/privacy/SensitiveNames.vue';
import PdfTextReview from '@/components/system-care/privacy/PdfTextReview.vue';
import { sensitiveNames } from '@/lib/system-care/privacy/sensitive';
import { inspectText } from '@/lib/system-care/privacy/pdfText';
import { dropped } from '@/lib/store';

const read = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call: read }));
enableAutoUnmount(afterEach);
afterEach(() => {
  read.mockReset();
});
const context: SystemCareContext = {
  tabId: 'desk',
  visible: true,
  revision: 1,
  busy: false,
  error: '',
  snapshot: null,
  folder: null,
};
const folder = (names: string[]): CareFolder => ({
  free: null,
  samePool: null,
  logical: 0,
  allocated: null,
  files: names.length,
  directories: 0,
  skipped: 0,
  linked: 0,
  truncated: false,
  rows: names.map((name) => ({ name, logical: 111, allocated: null, files: 1, skipped: 0, directory: false })),
});
const file = { handle: 'opaque', revision: 'r1', name: 'taxReturn2025.pdf', bytes: 111, info: null, error: null };
const pdf = { ...file, info: { type: 'pdf', encrypted: false, signed: false, pages: [{}] } };

it('distinguishes name clues from supported file types and limits the top-level list', () => {
  const hints = sensitiveNames(
    folder([
      'backupCodes.txt',
      'taxReturn2025.pdf',
      'birth_certificate.jpg',
      'lab-results.txt',
      'schoolRecords.doc',
      'notes.pdf',
      'IMG_0005.jpg',
      'id_rsa',
      'backupCodewords.txt',
    ]),
  );
  expect(hints.entries.map((row) => row.category)).toEqual([
    'Access details',
    'Finance',
    'Identity',
    'Health',
    'Personal records',
    'Access details',
  ]);
  expect(hints.other.map((row) => row.selection?.kind)).toEqual(['PDF', 'Photo']);
  expect(sensitiveNames(folder(['id.pdf', 'id.pdf', 'bad\u202E.pdf', 'a'.repeat(180) + '.jpg']))).toMatchObject({
    checked: 0,
    partial: true,
    entries: [],
    other: [],
  });
  const many = sensitiveNames(folder(Array.from({ length: 130 }, (_, i) => 'photo' + i + '.jpg')));
  expect(many).toMatchObject({ checked: 100, partial: true });
  expect(many.other).toHaveLength(100);
});

async function choose() {
  read
    .mockResolvedValueOnce({ folder: true, grant: 'private-folder' })
    .mockResolvedValueOnce({ folder: folder([file.name, 'ordinary.jpg']) })
    .mockResolvedValueOnce(null);
  const review = mount(SensitiveNames, { props: { context } });
  await review.get('[data-testid=sc-private-pick]').trigger('click');
  await flushPromises();
  expect(review.html()).not.toContain('taxReturn');
  expect(review.html()).not.toContain('ordinary.jpg');
  await review.get('[data-testid=sc-private-reveal]').trigger('click');
  return review;
}

it('requires a new choice after releasing the folder and refuses a mismatched input before inspection', async () => {
  const review = await choose();
  await review.get('[data-testid=sc-private-options]').trigger('click');
  expect(read.mock.calls.map((args) => args[0])).toEqual(['pickCareFolder', 'systemCare', 'forgetCareFolder']);
  read.mockResolvedValueOnce([{ ...file, bytes: 222 }]).mockResolvedValueOnce(null);
  await review.get('[data-testid=sc-share-pick]').trigger('click');
  await flushPromises();
  expect(read.mock.calls.slice(-2).map((args) => args[0])).toEqual(['pickFiles', 'forget']);
  expect(review.text()).toContain('same name');
  await review.get('[data-testid=sc-private-reveal]').trigger('click');
  expect(review.html()).not.toContain('taxReturn');
  expect(dropped.value).toBeNull();
});

it('offers a manually chosen photo even without a filename clue', async () => {
  const review = await choose();
  await review.get('[data-testid=sc-private-other]').trigger('click');
  expect(review.text()).toContain('File type only');
  await review.get('[data-testid=sc-private-options]').trigger('click');
  expect(review.find('[data-testid=sc-private-text]').exists()).toBe(false);
  const photo = { ...file, name: 'ordinary.jpg' };
  read
    .mockResolvedValueOnce([photo])
    .mockResolvedValueOnce({ ...photo, info: { type: 'image', metadata: [], hasGps: true } })
    .mockResolvedValueOnce(null);
  await review.get('[data-testid=sc-share-pick]').trigger('click');
  await flushPromises();
  expect(review.text()).toContain('Location data');
  expect(read.mock.calls.slice(-3).map((args) => args[0])).toEqual(['pickFiles', 'inspect', 'forget']);
  await review.setProps({ context: { ...context, revision: 2 } });
  expect(review.text()).not.toContain('ordinary.jpg');
  expect(dropped.value).toBeNull();
});

it('keeps only counts after separate text consent and releases the selection', async () => {
  const review = await choose();
  await review.get('[data-testid=sc-private-options]').trigger('click');
  read
    .mockResolvedValueOnce([file])
    .mockResolvedValueOnce(pdf)
    .mockResolvedValueOnce([
      { kind: 'email', text: 'private-address', context: 'private-text' },
      { kind: 'email', text: 'private-address-2', context: 'private-other' },
    ])
    .mockResolvedValueOnce(null);
  await review.get('[data-testid=sc-private-text-pick]').trigger('click');
  await flushPromises();
  expect(read.mock.calls.slice(-4).map((args) => args[0])).toEqual(['pickFiles', 'inspect', 'sensitive', 'forget']);
  expect(read).toHaveBeenLastCalledWith('forget', { handles: [file.handle] });
  const section = review.get('[data-testid=sc-private-text]');
  expect(section.get('li').text()).toContain('Email addresses');
  expect(section.get('.num').text()).toBe('2');
  expect(section.text()).not.toContain('private-');
  expect(section.text()).not.toContain('taxReturn');
});

it('rejects oversized, locked and ambiguous inputs before asking for PDF text', async () => {
  for (const files of [[file, { ...file, handle: 'two' }], [{ ...file, bytes: 26 * 1024 ** 2 }]]) {
    read.mockResolvedValueOnce(files).mockResolvedValueOnce(null);
    await expect(inspectText(() => true)).rejects.toThrow();
  }
  for (const info of [
    { ...pdf.info, encrypted: true },
    { ...pdf.info, pages: Array(101) },
  ]) {
    read
      .mockResolvedValueOnce([file])
      .mockResolvedValueOnce({ ...pdf, info })
      .mockResolvedValueOnce(null);
    await expect(inspectText(() => true)).rejects.toThrow();
  }
  expect(read.mock.calls.filter(([name]) => name === 'forget')).toHaveLength(4);
  expect(read.mock.calls.some(([name]) => name === 'sensitive')).toBe(false);
});

it('ignores a late choice on leaving the screen and releases it without opening it', async () => {
  let resolve!: (value: unknown) => void;
  read
    .mockImplementationOnce(
      () =>
        new Promise((finish) => {
          resolve = finish;
        }),
    )
    .mockResolvedValueOnce(null);
  const panel = mount(PdfTextReview, { props: { context } });
  await panel.get('[data-testid=sc-private-text-pick]').trigger('click');
  await panel.setProps({ context: { ...context, visible: false } });
  resolve([file]);
  await flushPromises();
  expect(read.mock.calls.map((args) => args[0])).toEqual(['pickFiles', 'forget']);
});
