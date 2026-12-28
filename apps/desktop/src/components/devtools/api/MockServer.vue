<script setup lang="ts">
import { computed, inject, ref, watch } from 'vue';
import type { ApiProject } from '@/bindings/ApiProject';
import type { MockRoute } from '@/bindings/MockRoute';
import type { ApiField } from '@/bindings/ApiField';
import AppIcon from '@/components/AppIcon.vue';
import { addressCredential, methods, pastedField, sensitive, unsafeRoute } from './request';
import { fieldSteps } from './path';
import { mock, refresh, reset, routesFromRequests, start } from './mock';
import { sessionKey } from './session';
import { holdsAny } from './variables';

const props = defineProps<{ project: ApiProject }>();
const port = ref(0);
const active = ref(Math.max(0, props.project.routes.length - 1));
const note = ref('');
watch(
  () => props.project,
  () => {
    active.value = 0;
    note.value = '';
  },
);
// A route may be added from the answer pane while this editor is hidden.
watch(
  () => props.project.routes.length,
  (length, before) => {
    note.value = '';
    if (length === before + 1) active.value = length - 1;
  },
  { flush: 'sync' },
);
const selectedTable = ref(0);
const source = computed(() => props.project.samples.tables[selectedTable.value] ?? props.project.samples.tables[0]);
const route = computed(() => props.project.routes[active.value]);
const errors: Record<number, string> = {
  400: 'Bad request',
  401: 'Unauthorized',
  404: 'Not found',
  422: 'Unprocessable content',
  429: 'Too many requests',
  500: 'Internal server error',
};
function secretField(field: string) {
  return fieldSteps(field).some(sensitive);
}
// The secrets that are entered now. Everything on this computer can ask the server.
const session = inject(sessionKey, undefined);
const known = computed(() => !!session && holdsAny([props.project.routes, props.project.samples], session.known.value));
const blocked = computed(
  () =>
    known.value ||
    props.project.routes.some(
      (r) =>
        unsafeRoute(r) ||
        r.when?.some((c) => secretField(c.field) || pastedField({ kind: 'plain', name: c.field, value: c.equals })),
    ),
);
const placeholders: Record<string, string> = {
  path: 'Parameter, or blank for path',
  header: 'Header name',
  query: 'Query parameter',
  body: 'JSON path or form key',
};
function importRoutes() {
  const routes = props.project.routes;
  const before = routes.length;
  const templates = routesFromRequests(props.project.requests);
  for (const entry of templates) {
    if (routes.length >= 200) break;
    if (routes.some((r) => r.path === entry.path && r.method === entry.method)) continue;
    routes.push(entry);
  }
  const count = routes.length - before;
  if (count) active.value = before;
  note.value = count
    ? 'Created ' + count + (count === 1 ? ' route.' : ' routes.') + ' Review the replies before starting the server.'
    : 'No new routes. Check the request paths and remove duplicates.';
  if (count < props.project.requests.length)
    note.value += ' Duplicate or unsafe paths and routes over the 200 limit were skipped.';
}
function move(by: number) {
  const index = active.value;
  const next = index + by;
  const list = props.project.routes;
  if (next < 0 || next >= list.length) return;
  const [current] = list.splice(index, 1);
  list.splice(next, 0, current!);
  active.value = next;
}
function duplicate() {
  const current = route.value;
  if (!current) return;
  props.project.routes.splice(active.value + 1, 0, {
    ...current,
    headers: current.headers.map((f) => ({ ...f })),
    when: current.when?.map((c) => ({ ...c })),
  });
  active.value = props.project.routes.indexOf(current) + 1;
}
function condition() {
  if (!route.value) return;
  route.value.when ??= [];
  route.value.when.push({ source: 'query', field: '', equals: '' });
}
function changeField(index: number, event: Event) {
  const rule = route.value?.when?.[index];
  if (!rule) return;
  rule.field = (event.target as HTMLInputElement).value;
  if (secretField(rule.field)) rule.equals = '';
}
function add(method = 'GET', path = '/items', table: string | null = null) {
  if (props.project.routes.length >= 200) {
    note.value = 'The server can have 200 routes. Remove unused routes to add more.';
    return;
  }
  const row: MockRoute = {
    method,
    path,
    table,
    status: method === 'POST' ? 201 : 200,
    delay: 0,
    body: table ? '' : '{"ok":true}',
    headers: [],
  };
  props.project.routes.push(row);
  active.value = props.project.routes.length - 1;
}
function tableRoutes() {
  const table = source.value?.name;
  if (!table) return;
  const path = '/' + encodeURIComponent(table);
  for (const method of ['GET', 'POST']) addIfNew(method, path, table);
  for (const method of ['GET', 'PUT', 'PATCH', 'DELETE']) addIfNew(method, path + '/:id', table);
  active.value = props.project.routes.findIndex((r) => r.path === path && r.method === 'GET');
}
function addIfNew(method: string, path: string, table: string) {
  if (!props.project.routes.some((r) => r.path === path && r.method === method)) add(method, path, table);
}
function remove() {
  props.project.routes.splice(active.value, 1);
  active.value = Math.max(0, active.value - 1);
}
function changeHeader(field: ApiField, index: number, event: Event) {
  const name = (event.target as HTMLInputElement).value;
  if (!route.value) return;
  route.value.headers[index] = sensitive(name)
    ? { kind: 'secret', name }
    : { kind: 'plain', name, value: field.kind === 'plain' ? field.value : '' };
}
function example(event: Event) {
  const select = event.target as HTMLSelectElement;
  const status = Number(select.value);
  const error = errors[status];
  if (error && route.value) Object.assign(route.value, { status, table: null, body: JSON.stringify({ error }) });
  select.value = '';
}
function launch() {
  if (blocked.value) return;
  if (!Number.isInteger(port.value) || port.value < 0 || port.value > 65535) {
    mock.warning = 'Use 0 for a free port, or choose a port from 1 to 65535.';
    return;
  }
  const fallback = new Set<string>();
  for (const entry of props.project.routes) {
    const key = entry.method + ' ' + entry.path;
    if (fallback.has(key)) {
      mock.warning = 'Keep one route without conditions at the bottom. Move it below the others or add a condition.';
      return;
    }
    if (!entry.when?.length) fallback.add(key);
  }
  void start(props.project, Number(port.value));
}
</script>
<template>
  <div class="server">
    <div v-if="mock.port" class="line">
      <strong>Server running</strong>
      <button class="btn" type="button" :disabled="mock.busy" @click="reset">Reset data</button>
      <span class="hint">Reset restores the original sample rows. Stop the server to change routes.</span>
    </div>
    <div v-else class="line">
      <label class="inline"
        >Port
        <input class="input num" aria-label="Port" type="number" min="0" max="65535" step="1" v-model.number="port" required
      /></label>
      <button class="btn" type="button" @click="launch" :disabled="mock.busy || !project.routes.length || blocked">
        {{ mock.busy ? 'Starting…' : 'Start server' }}
      </button>
      <span class="hint">Use 0 for a free port. Only local clients can connect.</span>
    </div>
    <div class="columns">
      <section class="pane" aria-label="Routes">
        <div class="line">
          <h3>Routes</h3>
          <button class="btn" type="button" :disabled="!!mock.port || mock.busy || project.routes.length >= 200" @click="add()">
            <AppIcon name="plus" :size="16" />Add route
          </button>
        </div>
        <button
          type="button"
          class="btn"
          aria-label="Create routes from requests"
          :disabled="!!mock.port || mock.busy || !project.requests.length || project.routes.length >= 200"
          @click="importRoutes"
        >
          Create routes from requests
        </button>
        <p class="hint">Use the paths from imported OpenAPI requests or your own requests. The first matching route wins.</p>
        <p role="status" v-if="note">{{ note }}</p>
        <div v-if="source" class="line">
          <select class="select grow" v-model="selectedTable" aria-label="Route table">
            <option v-for="(table, i) in project.samples.tables" :key="i" :value="i">{{ table.name }}</option>
          </select>
          <button class="btn" type="button" :disabled="!!mock.port || mock.busy" @click="tableRoutes">Add table routes</button>
        </div>
        <p v-else class="hint">Create sample data to serve records, or add a route for a fixed response.</p>
        <div class="route-list scroll">
          <button
            v-for="(item, index) in project.routes"
            :key="index"
            class="item"
            type="button"
            :aria-pressed="index === active"
            @click="active = index"
          >
            <span>{{ index + 1 }}</span><strong :data-method="item.method">{{ item.method }}</strong
            ><span class="clip">{{ addressCredential(item.path) ? 'Check the path' : item.path }}</span
            ><span class="hint"
              >{{ item.when?.length ? item.when.length + (item.when.length === 1 ? ' rule · ' : ' rules · ') : ''
              }}{{ item.status }}</span
            >
          </button>
        </div>
        <p v-if="source" class="hint">Table routes use the id field to find a row. GET accepts page and limit.</p>
      </section>
      <fieldset v-if="route" class="pane" :disabled="!!mock.port || mock.busy">
        <div class="line">
          <select class="select method" :data-method="route.method" aria-label="Route method" v-model="route.method">
            <option v-for="method in methods" :key="method">{{ method }}</option>
          </select>
          <input class="input grow" aria-label="Path" v-model="route.path" placeholder="/items/:id" spellcheck="false" />
          <button class="btn quiet" aria-label="Remove route" type="button" title="Remove route" @click="remove">
            <AppIcon name="trash" :size="16" />
          </button>
        </div>
        <div class="line">
          <button
            type="button"
            class="btn"
            aria-label="Duplicate route"
            :disabled="project.routes.length >= 200"
            @click="duplicate"
          >
            Duplicate route
          </button>
          <button type="button" class="btn quiet" aria-label="Move route up" :disabled="active === 0" @click="move(-1)">
            Move up
          </button>
          <button
            type="button"
            class="btn quiet"
            aria-label="Move route down"
            :disabled="active >= project.routes.length - 1"
            @click="move(1)"
          >
            Move down
          </button>
        </div>
        <div class="line">
          <strong>Match all conditions</strong>
          <button
            class="btn"
            type="button"
            aria-label="Add condition"
            :disabled="(route.when?.length ?? 0) >= 32"
            @click="condition"
          >
            Add condition
          </button>
        </div>
        <div class="line" v-for="(rule, i) in route.when" :key="i">
          <select class="select" :aria-label="'Condition ' + (i + 1) + ' source'" v-model="rule.source">
            <option value="path">Path</option>
            <option value="query">Query</option>
            <option value="header">Header</option>
            <option value="body">Body</option>
          </select>
          <input
            class="input grow"
            :value="rule.field"
            @input="changeField(i, $event)"
            :aria-label="'Condition ' + (i + 1) + ' field'"
            :placeholder="placeholders[rule.source]"
            autocomplete="off"
            spellcheck="false"
          />
          <span>is</span>
          <input
            class="input grow"
            :aria-label="'Condition ' + (i + 1) + ' equals'"
            v-model="rule.equals"
            :disabled="secretField(rule.field)"
            placeholder="Exact value"
            autocomplete="off"
            spellcheck="false"
          />
          <button type="button" class="btn quiet" :aria-label="'Remove condition ' + (i + 1)" @click="route.when?.splice(i, 1)">
            <AppIcon name="trash" :size="16" />
          </button>
        </div>
        <p v-if="route.when?.some((r) => r.source === 'body')" class="hint">
          Use a JSON field like items.0.id, a form key, or a blank field to match the entire body.
        </p>
        <p v-if="route.when?.some((r) => r.source === 'path')" class="hint">
          For /items/:id, use id to match its value. Leave the field blank for the entire path.
        </p>
        <div class="line">
          <label class="inline"
            >Status
            <input class="input num" aria-label="Response status" type="number" v-model.number="route.status" min="200" max="599"
          /></label>
          <label class="inline"
            >Delay (ms)
            <input
              class="input num"
              aria-label="Delay in milliseconds"
              type="number"
              min="0"
              max="30000"
              v-model.number="route.delay"
          /></label>
        </div>
        <div class="line">
          <select v-model="route.table" class="select grow" aria-label="Response source">
            <option :value="null">Fixed response</option>
            <option v-for="table in project.samples.tables" :key="table.name" :value="table.name">{{ table.name }}</option>
          </select>
          <select class="select grow" aria-label="Error response" @change="example">
            <option value="">Use an error response</option>
            <option v-for="(name, code) in errors" :key="code" :value="code">{{ code }} · {{ name }}</option>
          </select>
        </div>
        <template v-if="!route.table || route.status >= 400">
          <textarea class="input" v-model="route.body" rows="4" aria-label="Mock response body" spellcheck="false"></textarea>
          <p class="hint">Use :id in the path and {id} in the response to include a path value.</p>
        </template>
        <div v-for="(h, i) of route.headers" :key="i" class="line">
          <input
            class="input grow"
            :aria-label="'Response header ' + (i + 1) + ' name'"
            :value="h.name"
            placeholder="Header name"
            @input="changeHeader(h, i, $event)"
          />
          <input
            v-if="h.kind === 'plain'"
            class="input grow"
            :aria-label="'Response header ' + (i + 1) + ' value'"
            v-model="h.value"
            placeholder="Value"
          />
          <input
            v-else
            class="input grow"
            :aria-label="'Response header ' + (i + 1) + ' value'"
            disabled
            placeholder="Not allowed"
          />
          <button
            type="button"
            class="btn quiet"
            :aria-label="'Remove response header ' + (i + 1)"
            @click="route.headers.splice(i, 1)"
          >
            <AppIcon name="trash" :size="16" />
          </button>
        </div>
        <p v-if="blocked" class="warning" role="alert">Remove secrets from mock paths, conditions, headers and responses.</p>
        <button class="btn" type="button" @click="route.headers.push({ kind: 'plain', name: '', value: '' })">
          Add response header
        </button>
      </fieldset>
      <p v-else class="hint">
        Add a route, choose the reply, then start the server. Changes to records last until reset or stop.
      </p>
    </div>
    <section v-if="mock.port" class="pane">
      <div class="line">
        <h3>Recent requests</h3>
        <span class="hint">Last 200. Only route templates and status are kept.</span>
        <button class="btn quiet" type="button" @click="refresh">Refresh</button>
      </div>
      <p v-if="!mock.activity.length" class="hint">No requests yet. Send one from Requests.</p>
      <ol v-else class="activity scroll">
        <li v-for="(entry, i) in mock.activity" :key="i" class="line">
          <strong :data-method="entry.method">{{ entry.method }}</strong><span>{{ entry.route }}</span
          ><span class="num">{{ entry.status }}</span>
        </li>
      </ol>
    </section>
  </div>
</template>
<style scoped>
.server,
.pane {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: 12px;
  min-width: 0;
}
.columns {
  display: grid;
  grid-template-columns: minmax(230px, 2fr) minmax(0, 3fr);
  gap: 12px;
  align-items: start;
}
.pane {
  padding: 8px 0;
  border: 0;
  border-top: 1px solid var(--line);
  margin: 0;
}
.line,
.inline,
.item {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}
.line {
  flex-wrap: wrap;
}
.inline {
  font-size: 13px;
}
.num {
  width: 88px;
}
.method {
  width: 110px;
}
.grow {
  flex: 1 1 124px;
  min-width: 0;
}
.route-list,
.activity {
  max-height: 270px;
  min-width: 0;
}
.item {
  padding: 8px;
  border-radius: var(--r);
  width: 100%;
  font-size: 13px;
}
.item[aria-pressed='true'] {
  color: var(--api-ink);
  background: var(--api-soft);
  box-shadow: inset 3px 0 var(--api-accent);
}
.item .hint {
  margin-left: auto;
}
textarea {
  width: 100%;
  resize: vertical;
  font: 13px/1.5 var(--mono);
}
.warning {
  color: var(--warn);
  font-size: 13px;
}
@container (max-width:640px) {
  .columns {
    grid-template-columns: minmax(0, 1fr);
  }
}
[data-method='GET'] {
  color: var(--tint-ink);
}
[data-method='POST'] {
  color: var(--warn);
}
[data-method='PUT'],
[data-method='PATCH'] {
  color: var(--api-blue);
}
[data-method='DELETE'] {
  color: var(--danger);
}
</style>
