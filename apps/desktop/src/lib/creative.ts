/** Studio entry points are aliases of existing editors. A search can focus a field but never edits a file. */
export const creative = new Map([
  ['adjust-image', 'Image Studio'],
  ['convert-video', 'Video Studio'],
  ['convert-audio', 'Audio Studio'],
]);

export function noiseChoice(q: string) {
  return /^(?:(?:reduce|remove|clean up|filter) (?:background )?noise|denoise|noise reduction)$/.test(q);
}

export function creativeAction(q: string) {
  if (!q || q.length > 160 || /\b(pdf|document|spreadsheet|then|and|pages?|scan|browser)\b/.test(q)) return null;
  // The catalogue interprets file extensions. A stem like “video” in video.jpg is not a studio request.
  if (/[\p{L}\d_-]\.[a-z][a-z0-9]*\b/u.test(q)) return null;
  const words = q
    .replace(/\b(?:my|a|an|the|this|that|our|your)\b/g, ' ')
    .replace(/\s+/g, ' ')
    .trim();
  const route = (tool: string, focus?: string) => ({ tool, values: focus ? { $focus: focus } : ({} as Record<string, string>) });
  for (const [id, label] of creative) if (words === label.toLowerCase()) return route(id);
  const photo = /\b(?:photos?|images?|pictures?|photographs?|jpeg|jpg|png|selfie)\b/.test(words);
  const movie = /\b(?:videos?|movies?|films?|clips?|footage|mp4|webm|mov)\b/.test(words);
  const sound = /\b(?:audio|sounds?|voices?|music|songs?|podcasts?|recordings?|mp3s?|wav|speech|volume|loudness|hiss)\b/.test(
    words,
  );
  const join = /\b(?:join|stitch|combine|merge|concatenate)\b/.test(words);
  if (movie) {
    if (/\b(?:hiss|denoise|noise|noisy)\b/.test(words)) return route('convert-video', 'denoise');
    if (/\b(?:save|export|capture|extract|grab)\b.*\bframes?\b/.test(words)) return route('video-pictures');
    if (/\b(?:mute|silence)\b/.test(words) || (sound && /\b(?:remove|off|strip|delete|get rid of|without)\b/.test(words)))
      return route('convert-video', 'mute');
    if (sound && /\b(?:extract|save|export|separate)\b|\bto audio\b/.test(words)) return route('convert-audio', 'format');
    if (sound && /\b(?:add|insert|overlay|replace)\b/.test(words)) return route('video-sound');
    if (join) return route('merge-video');
    if (/\b(?:crop|vertical|portrait|square|landscape|horizontal|reframe)\b/.test(words)) return route('convert-video', 'crop');
    if (/\b(?:resize|dimensions|height|resolution)\b/.test(words)) return route('convert-video', 'height');
    if (/\b(?:turn|rotate|sideways|rotation)\b/.test(words)) return route('convert-video', 'rotation');
  }
  if (/\b(?:save|grab|extract|export)\b.*\bframe\b/.test(words) && photo) return route('video-pictures');
  if (photo || (!movie && !sound && /^(?:change|replace|remove) background$/.test(words))) {
    if (/\b(?:backdrop|background)\b/.test(words) && !/\bnoise\b/.test(words)) return route('remove-background');
    if (/\b(?:text|write|type|caption|label|arrow|annotate|cover)\b/.test(words)) return route('mark-image');
    if (
      /\b(?:lighten|lighter|light|lighting|brighter|brighten|brightness|contrast|exposure|noise|grain|denoise|darken|enhance|saturation)\b/.test(
        words,
      )
    )
      return route('adjust-image');
    if (/\b(?:rotate|sideways|turn over)\b/.test(words)) return route('rotate-image');
  }
  if (sound && join) return route('merge-audio');
  const media = (focus: string) => route(movie ? 'convert-video' : 'convert-audio', focus);
  if (!photo && (/\b(?:hiss|background noise)\b/.test(words) || (sound && /\b(?:noisy|noise|denoise|clean)\b/.test(words))))
    return media('denoise');
  if (!movie && !sound) return null;
  if (/\bfade[ -]?(?:in|out)\b/.test(words)) return media(/\bfade[ -]?out\b/.test(words) ? 'fadeOut' : 'fadeIn');
  if (/\b(?:normalise|normalize|level|even out|balance)\b/.test(words)) return media('normalize');
  if (/\b(?:louder|quieter|softer|gain|volume)\b/.test(words)) return media('gainDb');
  if (/\b(?:cut|trim|shorten|trimmed)\b/.test(words)) return media('start');
  if (/\b(?:speed|slower|faster|slow down)\b/.test(words)) return media('speed');
  if (/\b(?:compress|smaller|shrink)\b/.test(words)) return media('limit');
  return null;
}
