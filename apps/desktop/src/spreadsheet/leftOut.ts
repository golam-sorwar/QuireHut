import { plural } from '@/lib/format';

/** What lies on a sheet and is not in the result: charts, those that begin outside the chosen cells, and pictures. */
export interface LeftOut {
  charts: number;
  outside: number;
  pictures: number;
}
export const nothing = (): LeftOut => ({ charts: 0, outside: 0, pictures: 0 });
export const together = (all: readonly LeftOut[]) =>
  all.reduce(
    (sum, one) => ({
      charts: sum.charts + one.charts,
      outside: sum.outside + one.outside,
      pictures: sum.pictures + one.pictures,
    }),
    nothing(),
  );
/** The same words for the print preview, an export and a copy with values only. Empty when nothing is missing. */
export function leftOut({ charts, outside, pictures }: LeftOut, from: string): string {
  const parts = [
    charts && plural(charts, 'chart'),
    outside && plural(outside, 'chart') + ' outside the chosen cells',
    pictures && plural(pictures, 'picture'),
  ].filter((part) => !!part) as string[];
  if (!parts.length) return '';
  const one = charts + outside + pictures === 1;
  return `${new Intl.ListFormat('en-GB').format(parts)} ${one ? 'is' : 'are'} left out of ${from}.`;
}
