/** Reading back which parts of a picture its marks cover. */

/** Fractions of the picture, from 0 to 1. */
export interface CoveredArea {
  x: number;
  y: number;
  w: number;
  h: number;
}

/** The areas that saved marks hide. Anything that is not an area is left out. */
export function coveredAreas(marks: unknown): CoveredArea[] {
  const operations = (marks as { operations?: { op?: string; areas?: CoveredArea[] }[] } | null)?.operations;
  if (!Array.isArray(operations)) return [];
  return operations
    .filter((made) => made?.op === 'obscure' && Array.isArray(made.areas))
    .flatMap((made) => made.areas!)
    .filter((area) => [area?.x, area?.y, area?.w, area?.h].every(Number.isFinite) && area.w > 0 && area.h > 0);
}
