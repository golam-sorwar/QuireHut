import { bytes } from '@/lib/format';

/** A folder that was only partly measured is at least this large. */
export function measured(size: number, partial: boolean) {
  if (!partial) return bytes(size);
  return size ? 'At least ' + bytes(size) : 'Size unknown';
}
