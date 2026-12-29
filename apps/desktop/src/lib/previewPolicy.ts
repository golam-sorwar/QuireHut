/** Both preview builders put this before styles and user content. */
const policy =
  "default-src 'none'; img-src data:; style-src 'unsafe-inline'; font-src data:; form-action 'none'; base-uri 'none'";
export const previewPolicy = `<meta http-equiv="Content-Security-Policy" content="${policy}">`;

/** A full document can put content before its head. Enforce the policy before the first supplied tag. */
export function offlineDocument(html: string) {
  if (!html.includes(previewPolicy)) return '';
  const start = '<!doctype html><html><head><meta charset="utf-8">';
  if (html.startsWith(start + previewPolicy)) return html;
  return '<!doctype html>' + previewPolicy + html.replace(/^\s*<!doctype html>/i, '');
}
