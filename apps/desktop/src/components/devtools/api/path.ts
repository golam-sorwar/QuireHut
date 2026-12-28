/** A longer path leads nowhere. It is not taken apart, so that a file made for it cannot keep the program busy. */
const longest = 4096;
/** The names and numbers that lead to a value in an answer: `orders.0.id`, or `["a.b"].id` for a name that a dot cannot mark. */
export function fieldSteps(path: string): string[] {
  if (path.length > longest) return [path];
  // Text that is not a complete path in this form is only parted at its dots.
  return bracketed(path) ?? path.split('.');
}
const named = /^\[("(?:[^"\\]|\\.)*")\]/;
function bracketed(path: string) {
  const steps: string[] = [];
  for (let rest = path; ;) {
    const name = named.exec(rest);
    if (name) {
      try {
        steps.push(JSON.parse(name[1]!) as string);
      } catch {
        return;
      }
      rest = rest.slice(name[0].length);
      if (!rest) return steps;
      if (rest.startsWith('["')) continue;
      if (!rest.startsWith('.')) return;
      rest = rest.slice(1);
    } else {
      if (rest.startsWith('["')) return;
      const end = rest.search(/\.|\["/);
      steps.push(end < 0 ? rest : rest.slice(0, end));
      if (end < 0) return steps;
      rest = rest.slice(rest[end] === '.' ? end + 1 : end);
    }
  }
}
/** The other way round. Reading the result with `fieldSteps` gives the same steps for every name. */
export function fieldPath(steps: readonly string[]) {
  return steps.reduce((path, step) => {
    if (step && !/[\s.[\]"'\\]/.test(step)) return path ? path + '.' + step : step;
    return path + '[' + JSON.stringify(step) + ']';
  }, '');
}
