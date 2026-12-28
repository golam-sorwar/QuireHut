import type { ApiField } from '@/bindings/ApiField';
import { call } from '@/lib/bridge';
import type { Collection } from './collection';
import { blankRequest, projectProblem, type Secrets } from './request';
import type { Session } from './session';

export const isCurl = (text: string) => /^\s*curl(?:\.exe)?\s/i.test(text);

/** Reads a pasted command in the worker, which keeps secret values out of the answer. Nothing is run or sent. */
async function read(text: string, known: Secrets) {
  if (text.length > 2 << 20) throw Error();
  const data = (await call('runTool', { kind: 'api.import', handles: [], params: { text } })) as Collection;
  const request = data.project.requests[0];
  if (!request || projectProblem(data.project, known)) throw Error();
  return { request, variables: data.project.environments.flatMap((e) => e.variables), notes: data.warnings };
}

/** Puts the command into the request it was pasted into, or into a new one when that one already holds something. */
export async function pasteCurl(session: Session, text: string) {
  const { project, active, busy, status, failure, tab, credentials } = session;
  if (busy.value) return;
  // Another request can be chosen while the command is read.
  const now = session.request.value,
    { variables: known } = active.value;
  busy.value = true;
  failure.value = '';
  try {
    const { request, variables, notes } = await read(text, credentials);
    const stays = session.request.value === now;
    const used = !!(
      !project.value.requests.includes(now) ||
      now.query.length ||
      now.headers.length ||
      now.body ||
      now.fields?.length ||
      now.signIn ||
      now.description
    );
    if (used) {
      project.value.requests.push({ ...blankRequest(), ...request });
      if (stays) session.choose(project.value.requests.length - 1);
    } else {
      const name = now.name === blankRequest().name ? request.name : now.name;
      Object.assign(now, request, { name });
    }
    for (const field of variables) if (!known.some((v) => v.name === field.name)) known.push(field);
    const hidden = (list: ApiField[] = []) => list.filter((f) => f.kind === 'secret').length;
    const secrets = hidden(request.headers) + hidden(request.query) + hidden(request.fields) + hidden(variables);
    if (stays) tab.value = hidden(request.headers) ? 'Headers' : request.body || request.fields?.length ? 'Body' : 'Query';
    status.value =
      (used ? 'Added the command as a new request.' : 'Filled in the request from the command.') +
      (secrets
        ? ` ${secrets} secret ${secrets === 1 ? 'value was' : 'values were'} left out. Enter ${secrets === 1 ? 'it' : 'them'} again.`
        : '') +
      notes.map((note) => ' ' + note).join('');
  } catch {
    failure.value = 'Could not read this cURL command. Paste one command without pipes, files or shell variables.';
  } finally {
    busy.value = false;
  }
}
