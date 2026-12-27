import { describe, expect, it, vi } from 'vitest';
import { requestArtwork } from '@/lib/system-care/artwork';

const draw = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', () => ({ call: draw }));

describe('App artwork', () => {
  it('shares requests for visible rows and never accepts an external image', async () => {
    const a = '0123456789abcdef',
      b = 'abcdefabcdefabcd';
    const dataUrl = 'data:image/png;base64,abc=';
    draw.mockResolvedValueOnce([
      { token: a, dataUrl },
      { token: b, dataUrl: 'https://example.invalid/art.png' },
    ]);
    const painted = vi.fn(),
      skipped = vi.fn();
    requestArtwork(a, painted);
    requestArtwork(a, skipped)();
    requestArtwork('filename.exe', skipped);
    requestArtwork(b, skipped);
    await Promise.resolve();
    await Promise.resolve();
    expect(draw).toHaveBeenCalledExactlyOnceWith('careIcons', { tokens: [a, b] });
    expect(painted).toHaveBeenCalledWith(dataUrl);
    expect(skipped).not.toHaveBeenCalled();
  });
  it('keeps stale icons out of a replacement row with the same token', async () => {
    const token = '000000000000eeee';
    let send!: (value: unknown) => void;
    draw
      .mockReturnValueOnce(
        new Promise((resolve) => {
          send = resolve;
        }),
      )
      .mockResolvedValueOnce([]);
    const paint = vi.fn();
    const close = requestArtwork(token, paint);
    await Promise.resolve();
    close();
    requestArtwork(token, paint);
    send([{ token, dataUrl: 'data:image/png;base64,abc=' }]);
    await Promise.resolve();
    await Promise.resolve();
    expect(paint).not.toHaveBeenCalled();
  });
});
