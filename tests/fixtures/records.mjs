/** Entries of a list are the same record when these agree, wherever they stand now. */
const names = ['path', 'id', 'key', 'name'];
const equal = (a, b) => JSON.stringify(a) === JSON.stringify(b);
const same = (a, b) => {
  const by = names.find((name) => typeof a?.[name] === 'string');
  return !!by && b?.[by] === a[by];
};
const isObject = (v) => v !== null && typeof v === 'object';

function missing(before, after, at, found) {
  if (!isObject(before) || !isObject(after) || Array.isArray(before) !== Array.isArray(after)) {
    if (!equal(before, after)) found.push(at || 'everything');
    return;
  }
  if (!Array.isArray(before)) {
    for (const [key, value] of Object.entries(before)) {
      const place = at ? `${at}.${key}` : key;
      if (Object.hasOwn(after, key)) missing(value, after[key], place, found);
      else found.push(place);
    }
    return;
  }
  // Each later entry answers for one earlier entry only, so one of two contradicting records cannot stand for both.
  const free = [...after];
  const take = (at) => (at < 0 ? undefined : free.splice(at, 1));
  const changed = before.map((item, i) => [item, i]).filter(([item]) => !take(free.findIndex((other) => equal(item, other))));
  for (const [item, i] of changed) {
    const [match] = take(free.findIndex((other) => same(item, other))) ?? [];
    if (match === undefined) found.push(`${at}[${i}]`);
    else missing(item, match, `${at}[${i}]`, found);
  }
}

/** The places in a saved file that a later write no longer holds. Additions are no loss. Files that are not JSON must be equal. */
export function lost(before, after) {
  if (!after) return ['the file'];
  if (after.equals(before)) return [];
  try {
    const found = [];
    missing(JSON.parse(before), JSON.parse(after), '', found);
    return found;
  } catch {
    return ['its contents'];
  }
}
