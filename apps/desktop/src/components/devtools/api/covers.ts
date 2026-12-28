import { shallowReactive } from 'vue';
// Keep only verbs from the current session. Never cache URLs or project data.
export const projectCovers = shallowReactive(new Map<string, string[]>());
export function rememberMethods(file: string, requests: readonly { method: string }[]) {
  projectCovers.delete(file);
  if (projectCovers.size >= 24) projectCovers.delete(projectCovers.keys().next().value!);
  projectCovers.set(
    file,
    requests.slice(0, 4).map(({ method }) => (/^(GET|HEAD|POST|OPTIONS|PUT|PATCH|DELETE)$/.test(method) ? method : 'HTTP')),
  );
}
