import type { InjectionKey, Ref } from 'vue';

export interface Group {
  /** A higher rank leaves the row earlier when there is too little room. */
  rank: number;
  width: () => number;
  shown: Ref<boolean>;
}
export const toolRow: InjectionKey<{ add: (group: Group) => () => void; all: Readonly<Ref<boolean>> }> = Symbol('tool row');

/** Which groups stay, given their widths and the room there is. Groups of the same rank go together. */
export function fitting(groups: readonly { rank: number; width: number }[], room: number): Set<number> {
  const ranks = [...new Set(groups.map((g) => g.rank))].filter((r) => r > 0).sort((a, b) => b - a);
  const gone = new Set<number>();
  let used = groups.reduce((sum, g) => sum + g.width, 0);
  for (const rank of ranks) {
    if (used <= room) break;
    gone.add(rank);
    used -= groups.reduce((sum, g) => sum + (g.rank === rank ? g.width : 0), 0);
  }
  return gone;
}
