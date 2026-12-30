<script setup lang="ts">
import { computed, ref } from 'vue';
import type { Options } from '@/lib/studio/document';
import type { Mode } from '@/lib/studio/engine';
import { forgetSchema, saveSchema, savedSchemas, type SavedSchema } from '@/lib/studio/library';
defineProps<{ mode: Mode }>();
const o = defineModel<Options>({ required: true });
const comparison = computed({
  get: () => (!o.value.patch ? 'Differences' : o.value.mergePatch ? 'Merge Patch' : 'JSON Patch'),
  set(value: string) {
    o.value.patch = value !== 'Differences';
    o.value.mergePatch = value === 'Merge Patch';
  },
});
// Schemas kept on this computer, shared by every check and document that asks for them.
const picked = ref(''),
  name = ref(''),
  note = ref(''),
  saved = ref<SavedSchema[]>(savedSchemas());
function refresh() {
  saved.value = savedSchemas();
  picked.value = '';
}
function load() {
  const found = saved.value.find((s) => s.name === picked.value);
  if (found) o.value.schema = found.text;
}
function keep() {
  try {
    saveSchema(name.value, o.value.schema);
    note.value = 'Saved “' + name.value.trim() + '”.';
    name.value = '';
    refresh();
  } catch (e) {
    note.value = e instanceof Error ? e.message : String(e);
  }
}
function forget() {
  if (forgetSchema(picked.value)) {
    note.value = 'Forgot “' + picked.value + '”.';
    refresh();
  }
}
</script>
<template>
  <div class="opts">
    <template v-if="mode === 'Format' || mode === 'Table' || (mode === 'Convert' && ['json', 'jsonl', 'csv'].includes(o.to))">
      <label v-if="mode === 'Format' || (mode === 'Convert' && o.to === 'json')"
        >Indent
        <select v-model.number="o.indent">
          <option :value="0">Tab</option>
          <option v-for="n in 8" :key="n" :value="n">{{ n }} spaces</option>
        </select></label
      >
      <label
        >Lines
        <select v-model="o.eol">
          <option>LF</option>
          <option>CRLF</option>
        </select></label
      >
      <label><input v-model="o.newline" type="checkbox" /> Final newline</label>
    </template>
    <template v-if="mode === 'Format'">
      <label
        >Key order
        <select v-model="o.order">
          <option>Preserve</option>
          <option>Ascending</option>
          <option>Descending</option>
        </select></label
      >
      <label><input v-model="o.recursive" type="checkbox" /> Sort nested keys</label>
      <label><input v-model="o.inline" type="checkbox" /> Short arrays inline</label>
      <label
        >Unicode
        <select v-model="o.unicode">
          <option>Preserve</option>
          <option>Escape</option>
          <option>Unescape</option>
        </select></label
      >
    </template>
    <template v-if="mode === 'Compare'">
      <template v-if="o.compare === 'Semantic'">
        <label>Match arrays by <input v-model="o.matchKey" placeholder="Key, e.g. id" /></label>
        <label v-if="!o.matchKey"
          >Output
          <select v-model="comparison" aria-label="Comparison output">
            <option>Differences</option>
            <option>JSON Patch</option>
            <option>Merge Patch</option>
          </select>
        </label>
      </template>
      <label v-else><input v-model="o.ignoreSpace" type="checkbox" /> Ignore whitespace outside strings</label>
    </template>
    <template v-if="(mode === 'Convert' && [o.from, o.to].includes('csv')) || mode === 'Table'">
      <label
        >Delimiter
        <select v-model="o.delimiter">
          <option value=",">Comma</option>
          <option value=";">Semicolon</option>
          <option :value="'\t'">Tab</option>
          <option value="|">Pipe</option>
        </select></label
      >
      <label><input type="checkbox" v-model="o.header" /> Header row</label>
      <template v-if="o.from === 'json' || mode === 'Table'"
        ><label><input type="checkbox" v-model="o.flatten" /> Flatten objects</label
        ><label>Null as <input v-model="o.nullText" maxlength="32" placeholder="Blank" /></label
      ></template>
    </template>
    <label v-if="mode === 'Convert' && o.to === 'xml'">XML root <input v-model="o.root" maxlength="80" /></label>
    <template v-if="mode === 'Generate Code'">
      <template v-if="o.target === 'TypeScript'">
        <label><input type="checkbox" v-model="o.alias" /> Type alias</label>
        <label><input type="checkbox" v-model="o.immutable" /> Readonly fields</label>
      </template>
      <label v-if="!['SQL INSERT', 'JSON Schema'].includes(o.target)"
        ><input type="checkbox" v-model="o.nested" /> Nested models</label
      >
      <template v-if="['Dart', 'PHP'].includes(o.target)">
        <label
          >Field names
          <select v-model="o.casing">
            <option>Original</option>
            <option>camelCase</option>
            <option>snake_case</option>
          </select></label
        >
        <label
          ><input type="checkbox" v-model="o.methods" />
          {{ o.target === 'Dart' ? 'fromJson / toJson' : 'fromArray / toArray' }}</label
        >
        <label v-if="o.target === 'Dart'"><input type="checkbox" v-model="o.copyWith" /> copyWith</label>
        <label v-else>Namespace <input v-model="o.namespace" placeholder="App\Models" /></label>
      </template>
      <template v-if="o.target === 'SQL INSERT'">
        <label
          >Dialect
          <select v-model="o.dialect">
            <option>PostgreSQL</option>
            <option>MySQL</option>
            <option>SQLite</option>
          </select></label
        >
        <label
          >Statements
          <select v-model="o.sql">
            <option>Insert</option>
            <option>Create</option>
            <option>Both</option>
          </select></label
        >
        <label v-if="o.sql !== 'Insert'">Primary key <input v-model="o.primary" placeholder="Optional" /></label>
      </template>
    </template>
    <slot />
    <label v-if="mode === 'Format'" class="schema"
      >Local JSON Schema · 2020-12 subset: type, properties, required, items, additionalProperties, enum, boolean schemas, $defs
      and local $ref
      <textarea
        v-model="o.schema"
        aria-label="Local JSON Schema"
        placeholder="Paste an optional schema…"
        rows="3"
        spellcheck="false"
      />
    </label>
    <div v-if="mode === 'Format'" class="saved">
      <select v-model="picked" aria-label="Saved schemas" @change="load">
        <option value="">Use a saved schema…</option>
        <option v-for="s in saved" :key="s.name" :value="s.name">{{ s.name }}</option>
      </select>
      <input v-model="name" aria-label="Name for the schema" placeholder="Name" maxlength="80" autocomplete="off" />
      <button :disabled="!o.schema || !name.trim()" @click="keep">Save</button>
      <button :disabled="!picked" @click="forget">Forget</button>
      <span v-if="note" role="status">{{ note }}</span>
    </div>
  </div>
</template>
<style scoped>
.opts {
  display: contents;
}
.schema {
  flex-basis: 100%;
  flex-wrap: wrap;
}
.schema textarea {
  width: 100%;
  resize: vertical;
}
.saved {
  flex-basis: 100%;
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}
</style>
