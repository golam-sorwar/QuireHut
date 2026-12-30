import type { ApiHistorySource } from '@/bindings/ApiHistorySource';
import { otherServers as enabled } from '@/lib/features';
import { AppError, asError, call, native } from '@/lib/bridge';
import type { Reply } from './checks';
import { SendError, type Failure } from './outcome';
import { omitCookies, type SessionRequest } from './request';

export { enabled };
type Options = {
  source?: ApiHistorySource;
  protected?: boolean;
  run?: boolean;
  hosts?: string[];
  runId?: string;
  uploads?: { field: string; handle: string }[];
};
function address(input: string) {
  try {
    if (/[\s\\]/.test(input)) return;
    const url = new URL(input);
    if (!['http:', 'https:'].includes(url.protocol) || url.username || url.password || url.hash || url.hostname.includes('{'))
      return;
    return url;
  } catch {
    return;
  }
}
function local(url: URL) {
  return /^(localhost|127(?:\.\d+){3}|\[::1\])$/.test(url.hostname);
}
const here = 'Sends to this computer',
  unknown = 'Check the server address';
export function displayTarget(input: string) {
  const url = address(input);
  if (!url) return unknown;
  if (local(url)) return here;
  return 'Sends to ' + url.host + (url.protocol === 'http:' ? ' · Not encrypted' : '');
}
/** Whether a destination is a server that is not on this computer. */
export const away = (destination: string) => destination !== here && destination !== unknown;
/** Where requests may go, and what that means for the destination a request has now. */
export function reach(destination: string, allowed: boolean) {
  if (allowed)
    return away(destination) ? destination : destination === here ? here + ' · Other servers allowed' : 'Other servers allowed';
  const [host] = destination.replace('Sends to ', '').split(' · ');
  return 'This computer only' + (away(destination) ? ' · ' + host + ' is not allowed' : '');
}

type Setting = { act: 'clear' | 'enable' | 'identity' | 'authority' } | { act: 'proxy'; address: string };
function refused(detail: string) {
  return new SendError({ failure: { code: 'invalidRequest', detail }, outcome: 'notSent', status: null });
}
export { refused };
async function desktop<T>(command: string, args: Record<string, unknown>) {
  if (!native) throw refused('QuireHut sends requests only to this computer.');
  const { invoke } = await import('@tauri-apps/api/core');
  try {
    return await invoke<T>(command, args);
  } catch (e) {
    throw new AppError(asError(e));
  }
}
export async function configure(setting: Setting) {
  if (setting.act === 'clear') enabled.value = false;
  if (native || setting.act !== 'clear') await desktop<void>('api_settings', { setting });
  if (setting.act === 'enable') enabled.value = true;
}
export async function sendApi(
  { [omitCookies]: omitSessionCookies = false, ...request }: SessionRequest,
  secrets: string[],
  operation: string,
  environment: string,
  options: Options = {},
): Promise<Reply> {
  const url = address(request.address);
  if (!url || secrets.some((s) => s && url.origin.includes(s)))
    throw refused('Check the server address. Use secret variables only in fields, headers and the body.');
  const uploads = options.uploads ?? [];
  const action = {
    intent: options.run ? 'run' : 'send',
    protected: !!options.protected,
    target: url.origin,
    runId: options.runId ?? '',
    hosts: options.hosts ?? [],
  };
  const data = { request, source: options.source, secrets, operation, environment, uploads, omitSessionCookies };
  let result: Reply | Failure;
  if (local(url) && url.protocol === 'http:' && !['client', 'pkce'].includes(request.signIn?.kind ?? '')) {
    if (options.protected && ['POST', 'PUT', 'PATCH', 'DELETE'].includes(request.method)) {
      if (native)
        await desktop('api_confirm_local', { action, method: request.method }).catch((error) => {
          throw new SendError({ failure: asError(error), outcome: 'notSent', status: null });
        });
      else if (!window.confirm('Send ' + request.method + ' to this protected environment on this computer?'))
        throw refused('Request cancelled. Review the environment before sending.');
    }
    result = (await call('apiStudio', { ask: { act: 'send', ...data } })) as Reply | Failure;
  } else {
    if (!local(url) && !enabled.value) throw refused('QuireHut sends requests only to this computer.');
    result = await desktop<Reply | Failure>('api_send', { exchange: { ...data, action } });
  }
  if ('failure' in result) throw new SendError(result);
  return result;
}
export async function cancelApi(operation: string) {
  await call('apiStudio', { ask: { act: 'cancel', operation } });
}
export async function signIn(
  config: import('@/bindings/ApiSignIn').ApiSignIn,
  secret: string,
  environment: string,
  input: string,
) {
  const url = address(input);
  if (!url) throw refused('Enter the resource server address before signing in.');
  if (!local(url) && !enabled.value) throw refused('Allow requests to other servers before signing in.');
  await desktop('api_sign_in', { config, secret, environment, resource: url.origin });
}
