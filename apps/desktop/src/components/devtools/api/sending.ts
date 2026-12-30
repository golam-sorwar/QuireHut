import { computed, ref, shallowRef } from 'vue';
import type { ApiRequest } from '@/bindings/ApiRequest';
import type { OpenedFile } from '@/bindings/OpenedFile';
import { asError, call } from '@/lib/bridge';
import { explain } from '@/lib/format';
import { answerSecrets, checkedReply, evaluate, type Reply } from './checks';
import { cancelApi, displayTarget, refused, sendApi } from './dispatch';
import { mock, refresh, routeFromAnswer } from './mock';
import { interrupted, outcomes } from './outcome';
import { coverText } from './cover';
import { blankRequest, projectProblem } from './request';
import type { Other } from './response';
import { releaseReply } from './runner';
import type { Session } from './session';

/** Sending the chosen request, its answer, and what can be made from that answer. */
export function createSending(session: Session, waiting: () => boolean) {
  const { project, request, environment, environmentId, ready, checks, captures, sending, running, busy, failure } = session;
  const response = shallowRef<Reply | null>(null),
    previous = shallowRef<Reply | null>(null),
    problem = ref('');
  const sentRequest = shallowRef<ApiRequest>();
  /** The prepared request and its secrets of the last send, so a follow-up can repeat it for another page. */
  const lastSent = shallowRef<{ request: ApiRequest; secrets: string[] }>();
  const protectedValues = computed(() => [
    ...new Set([...session.known.value, ...((response.value && answerSecrets.get(response.value)) || [])]),
  ]);
  const operation = ref(''),
    cancelled = ref(false);
  // Keep the destination of the in-flight request visible even if the user
  // starts editing another request while the server is working.
  const sentTarget = ref('');
  const serverRevision = ref(0);

  // Only the text shown is kept to compare with. The rest of an earlier answer is let go.
  const earlier = shallowRef<(Reply & { at: string })[]>([]);
  let answered = '';
  const clock = new Intl.DateTimeFormat(undefined, { timeStyle: 'medium' });
  function keep(reply: Reply | null) {
    previous.value = reply;
    if (!reply) return;
    void releaseReply(reply);
    if (!reply.more && !reply.binary) earlier.value = [{ ...reply, at: answered }, ...earlier.value].slice(0, 5);
  }
  const others = computed<Other[]>(() => [
    ...earlier.value.map((r) => ({ label: 'Answer from ' + r.at + ' · ' + r.status, status: r.status, body: r.body })),
    ...project.value.routes
      .filter((r) => r.method === candidate.value?.method && r.path === candidate.value.path && !r.table && r.body)
      .map((r) => ({ label: 'Example · ' + r.method + ' ' + r.path + ' · ' + r.status, status: r.status, body: r.body })),
  ]);

  function reset() {
    earlier.value = [];
    if (response.value) void releaseReply(response.value);
    response.value = null;
    sentRequest.value = undefined;
    lastSent.value = undefined;
    previous.value = null;
    problem.value = '';
  }
  session.forget.add(reset);

  const blocked = computed(
    () => busy.value || running.value || !!ready.value.missing.length || !!ready.value.problems.length || waiting(),
  );
  async function cancel() {
    if (!operation.value || cancelled.value) return;
    cancelled.value = true;
    try {
      await cancelApi(operation.value);
    } catch {
      if (sending.value) problem.value = 'Could not cancel this request. Wait for the server to respond.';
    }
  }
  async function send() {
    const target = request.value,
      env = environment.value;
    const input = ready.value;
    if (sending.value || blocked.value) return;
    const scope = environmentId.value;
    const template = { ...blankRequest(), address: target.address, method: target.method };
    operation.value = crypto.randomUUID();
    cancelled.value = false;
    const rules = checks.value.map((c) => ({ ...c }));
    const values = captures.value.get(env) ?? new Map<string, string>();
    // A failed or cancelled step must not leave the previous result active.
    for (const rule of rules) if (rule.kind === 'capture') values.delete(rule.value);
    captures.value.set(env, values);
    sentTarget.value = displayTarget(input.preview.address);
    sending.value = true;
    keep(response.value);
    response.value = null;
    problem.value = '';
    const line = session.log.add(input.preview, input.secrets);
    try {
      const sent = await sendApi(input.request, input.secrets, operation.value, scope, {
        source: { send: session.selected.value + 1 },
        protected: session.active.value.protected,
        uploads: session.uploads.value,
      });
      line.answered(sent);
      const reply = await checkedReply(sent, rules, () => cancelled.value).catch(() => sent);
      if (!project.value.requests.includes(target) || scope !== environmentId.value || cancelled.value) {
        void releaseReply(reply);
        if (cancelled.value) line.failed('Cancelled');
        if (cancelled.value && target === request.value && scope === environmentId.value)
          problem.value = `Request cancelled. The server answered with HTTP ${reply.status}.`;
        return;
      }
      if (target !== request.value) {
        void releaseReply(reply);
        return;
      }
      sentRequest.value = template;
      // Keep the prepared request, so that the answer can offer to collect the pages after it.
      lastSent.value = { request: input.request, secrets: input.secrets };
      answerSecrets.set(reply, input.secrets);
      response.value = reply;
      answered = clock.format(new Date());
      const { captured, results } = evaluate(reply, rules);
      const missed = results.filter((result) => !result.ok).length;
      if (missed) line.failed(missed + ' of ' + results.length + (results.length === 1 ? ' check' : ' checks') + ' failed');
      if (missed || (!rules.some((rule) => rule.kind !== 'capture') && (reply.status < 200 || reply.status >= 300))) return;

      // A new list, so that everything that was worked out from the old one is worked out again.
      captures.value.set(env, new Map([...values, ...captured]));
    } catch (e) {
      const receipt = interrupted(input.request.method, e);
      const { outcome, status } = receipt;
      const message = cancelled.value ? 'Cancelled' : coverText(explain(asError(e)).title, input.secrets);
      line.failed(message, receipt);
      if (target === request.value && scope === environmentId.value)
        problem.value =
          outcome === 'uncertain'
            ? 'May have been applied. Check the server before repeating this change.'
            : status
              ? `HTTP ${status} · ${outcomes[outcome]}`
              : outcomes[outcome] + ' · ' + message;
    } finally {
      operation.value = '';
      sending.value = false;
      if (mock.port) void refresh().catch(() => {});
    }
  }
  function openResult(index: number, reply: Reply | null) {
    session.choose(index);
    reset();
    response.value = reply;
  }

  const candidate = computed(() =>
    response.value && sentRequest.value ? routeFromAnswer(sentRequest.value, response.value) : null,
  );
  function makeRoute() {
    if (mock.port || mock.busy) {
      failure.value = 'Stop the mock server before changing its routes.';
      return;
    }
    if (!candidate.value || !response.value || !sentRequest.value) {
      failure.value = 'Couldn’t create a route. Choose a complete text answer without credentials.';
      return;
    }
    if (project.value.routes.length >= 200) {
      failure.value = 'Remove a route before adding more. A server can have up to 200 routes.';
      return;
    }
    // Build a fresh example at the boundary, checking individual JSON values even for short credentials.
    const route = routeFromAnswer(sentRequest.value, response.value, protectedValues.value);
    if (!route || projectProblem({ ...project.value, routes: [route] }, protectedValues.value)) {
      failure.value = 'Remove secret values before creating a route.';
      return;
    }
    project.value.routes.push(route);
    serverRevision.value++;
    session.area.value = 'server';
  }
  const canOpenAnswer = computed(
    () => !!(response.value?.id && !response.value.binary && /(?:^|\b)(?:csv|json)(?:$|\b)/i.test(response.value.mime ?? '')),
  );
  /** Sends the same prepared request again to one next-page address. Only the same server, and only what was sent. */
  const collectPage = computed(() => {
    const base = lastSent.value;
    if (!base || session.uploads.value.length) return;
    const origin = new URL(base.request.address).origin;
    return (link: string) => {
      if (new URL(link).origin !== origin) throw refused('A next page left the server of this request. Collection stopped.');
      return sendApi({ ...base.request, address: link }, base.secrets, crypto.randomUUID(), session.environmentId.value, {
        protected: session.active.value.protected,
      });
    };
  });
  async function sheetAnswer() {
    const id = response.value?.id;
    if (!id) throw Error();
    return (await call('apiStudio', { ask: { act: 'sheet', id, secrets: protectedValues.value } })) as OpenedFile;
  }
  return {
    response,
    protectedValues,
    previous,
    others,
    problem,
    cancelled,
    sentTarget,
    serverRevision,
    blocked,
    candidate,
    canOpenAnswer,
    collectPage,
    reset,
    send,
    cancel,
    openResult,
    makeRoute,
    sheetAnswer,
  };
}
export type Sending = ReturnType<typeof createSending>;
