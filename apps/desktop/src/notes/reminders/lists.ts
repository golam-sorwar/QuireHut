/** Saved alongside notebook searches, but never containing the search box or task text. */
export const listPrefix = 'task-list:v1:';
export function taskList(raw: string) {
  if (!raw.startsWith(listPrefix) || raw.length > 512) return;
  try {
    const fields: unknown = JSON.parse(raw.slice(listPrefix.length));
    if (!Array.isArray(fields) || fields.length !== 4 || !fields.every((v) => typeof v === 'string' && !/\p{Cc}/u.test(v)))
      return;
    const [name, folder, tag, priority] = fields as [string, string, string, string];
    if (!name || name.trim() !== name || name.length > 80 || !(tag || folder || priority)) return;
    if (!['', 'high', 'normal', 'low'].includes(priority)) return;
    return { raw, name, folder, tag, priority };
  } catch {
    // An ordinary saved search can start with the same words.
    return;
  }
}
