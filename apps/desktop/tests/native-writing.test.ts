import { expect, it, vi } from 'vitest';
import { previewRewrite } from '@/lib/writing';
import { rewriteOffline } from '@/lib/bridge';

vi.mock('@/lib/bridge', () => ({ native: true, rewriteOffline: vi.fn() }));

it('uses only the selected text and action, without retrying a failed native edit', async () => {
  const request = { text: 'test sentence', action: 'rewrite' } as const;
  const controller = new AbortController();
  vi.mocked(rewriteOffline).mockRejectedValueOnce(new Error('Unavailable'));
  await expect(previewRewrite(request, controller.signal)).rejects.toThrow('Unavailable');
  expect(rewriteOffline).toHaveBeenCalledExactlyOnceWith(request.text, request.action);
  vi.mocked(rewriteOffline).mockResolvedValueOnce('Late suggestion');
  const pending = previewRewrite(request, controller.signal);
  controller.abort();
  await expect(pending).rejects.toMatchObject({ name: 'AbortError' });
});
