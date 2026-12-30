import type { Block } from './review';

/** These are visible placeholders in body text, not Word's automatic fields. */
const pattern = /\[\[([\p{L}\p{N}][\p{L}\p{M}\p{N} ._-]{0,63})\]\]/gu;

export function placeholder(name: string) {
  const text = `[[${name}]]`;
  return text.match(pattern)?.[0] === text ? text : '';
}

export function documentFields(blocks: Block[]) {
  const names = new Set<string>();
  let count = 0,
    first: number | undefined;
  blocks.forEach((block, i) => {
    if (block.hidden) return;
    for (const hit of block.text.matchAll(pattern)) {
      count++;
      first ??= i;
      // Bound the size of the menu, not the number of fields that can be filled.
      if (names.size < 100) names.add(hit[1]!);
    }
  });
  return { names, count, first };
}
