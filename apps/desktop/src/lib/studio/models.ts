import { type JsonNode } from '../exact_json';
import type { Options } from './document';

const mappings = {
  Python: ['str', 'bool', 'int', 'float', 'list[Any]', 'dict[str, Any]', 'Any'],
  Go: ['string', 'bool', 'int64', 'float64', '[]any', 'map[string]any', 'any'],
  Rust: ['String', 'bool', 'i64', 'f64', 'Vec<serde_json::Value>', 'serde_json::Value', 'serde_json::Value'],
  'C#': ['string', 'bool', 'long', 'double', 'object[]', 'object', 'object'],
  Java: ['String', 'Boolean', 'Long', 'Double', 'Object[]', 'Object', 'Object'],
  Kotlin: ['String', 'Boolean', 'Long', 'Double', 'List<Any?>', 'Map<String, Any?>', 'Any'],
  Swift: ['String', 'Bool', 'Int64', 'Double', '', '', ''],
};
export const languages = ['TypeScript', 'Dart', 'PHP', 'SQL INSERT', 'JSON Schema', ...Object.keys(mappings)];

// Only integer tokens take this path. Avoid constructing a BigInt from an unbounded input.
export function integerRange(raw: string) {
  if (raw.length > 20) return 'large';
  const n = BigInt(raw);
  if (n !== BigInt.asIntN(64, n)) return 'large';
  return n < -9007199254740991n || n > 9007199254740991n ? 'int64' : 'safe';
}

export function childName(name: string, key: string, i: number) {
  return name + '_' + (i + 1) + '_' + (key.replace(/[^A-Za-z0-9]/g, '').slice(0, 24) || 'Child');
}

export function model(root: JsonNode, o: Options) {
  const nodes = root.kind === 'array' ? root.items : [root];
  if (!nodes.length || nodes.some((n) => n.kind !== 'object')) throw Error('Choose an object or array of objects.');
  const name = o.name;
  const t = o.target;
  if (
    !/^[A-Z][A-Za-z0-9_]{0,80}$/.test(name) ||
    (t === 'Python' && /^(None|True|False)$/.test(name)) ||
    (t === 'Swift' && name === 'CodingKey') ||
    /^(String|Int|Int64|Bool|Boolean|Double|Long|Object|List|Map|Any|Self|Type|Codable|Optional|CodingKeys|Vec|Option|Serialize|Deserialize|System)$/.test(
      name,
    )
  )
    throw Error('Choose a distinct model name starting with a capital letter.');
  const types = mappings[t as keyof typeof mappings];
  // Go and Gson decode untyped numbers as doubles. serde_json can also fall back to a double beyond 64 bits.
  function checkUntyped(value: JsonNode) {
    if (t !== 'Rust' && t !== 'Go' && t !== 'Kotlin') return;
    if (value.kind === 'array') value.items.forEach(checkUntyped);
    else if (value.kind === 'object') value.entries.forEach(([, child]) => checkUntyped(child));
    else if (value.kind === 'number' && /^-?\d{16,}$/.test(value.text)) {
      const range = integerRange(value.text);
      if (range === 'large' || (t !== 'Rust' && range === 'int64'))
        throw Error('An untyped value could round a large integer. Use nested models or choose a narrower sample.');
    }
  }
  let budget = 250000;
  function record(nodes: JsonNode[], name: string, depth: number): string {
    const groups = new Map<string, JsonNode[]>();
    for (const node of nodes)
      if (node.kind === 'object') {
        for (const [key, value] of node.entries) {
          if (!groups.has(key)) groups.set(key, []);
          groups.get(key)!.push(value);
        }
      }
    const fields = [...groups];
    budget -= nodes.length * fields.length;
    if (!fields.length || fields.length > 500 || budget < 0) throw Error('Use 1–500 fields and up to 250,000 cells.');
    const children: string[] = [];
    function infer(samples: JsonNode[], child: string, level: number): string {
      if (level > 16 || child.length > 160) throw Error('Shorten the model name or select a smaller subtree.');
      const values = samples.filter((v) => v.kind !== 'null');
      const first = values[0];
      if (!first || values.some((v) => v.kind !== first.kind)) {
        values.forEach(checkUntyped);
        return types[6]!;
      }
      if (first.kind === 'string') return types[0]!;
      if (first.kind === 'boolean') return types[1]!;
      if (first.kind === 'number') {
        let decimal = false,
          wide = false,
          large = false;
        for (const value of values)
          if (value.kind === 'number') {
            if (!/^-?\d+$/.test(value.text)) decimal = true;
            else {
              const range = integerRange(value.text);
              wide ||= range !== 'safe';
              large ||= range === 'large';
            }
          }
        if (decimal && wide) throw Error('This field mixes large integers and decimals. Choose a narrower sample.');
        if (large && t !== 'Python') {
          if (t === 'Java') return 'java.math.BigInteger';
          throw Error('An integer exceeds the signed 64-bit range. Choose Python or Java.');
        }
        return types[decimal ? 3 : 2]!;
      }
      if (first.kind === 'object') {
        if (!o.nested || !values.some((v) => v.kind === 'object' && v.entries.length)) {
          values.forEach(checkUntyped);
          return types[5]!;
        }
        children.push(record(values, child, level));
        return child;
      }
      const items = values.flatMap((v) => (v.kind === 'array' ? v.items : []));
      let item = infer(items, child, level + 1);
      if (!item) return '';
      if (items.some((v) => v.kind === 'null')) item = optional(item, t);
      if (t === 'Go') return '[]' + item;
      if (t === 'Rust') return `Vec<${item}>`;
      if (t === 'Python') return `list[${item}]`;
      if (t === 'Swift') return `[${item}]`;
      if (t === 'Kotlin') return `List<${item}>`;
      return item + '[]';
    }
    const used = new Set([name, 'field', 'CodingKeys']);
    const keys: string[] = [];
    const lines = fields.map(([key, samples], i) => {
      if (key.length > 256 || /[\x00-\x1f\u2028\u2029]/.test(key)) throw Error('Use short keys without control characters.');
      let type = infer(samples, childName(name, key, i), depth + 1);
      if (!type) throw Error('Swift needs a known type for every field and array item. Check nested models and mixed values.');
      if (samples.length < nodes.length || samples.some((v) => v.kind === 'null')) type = optional(type, t);
      let id = key.replace(/[^a-zA-Z0-9_]/g, '_');
      if (
        !/^[A-Za-z]/.test(id) ||
        (t === 'Rust' && /^(become|box|gen|macro|match|priv|typeof|unsized|virtual)$/.test(id)) ||
        (t === 'Java' && /^(goto|instanceof|native|strictfp|synchronized|transient|volatile)$/.test(id)) ||
        (t === 'Kotlin' && /^(fun|typealias|typeof|when)$/.test(id)) ||
        (t === 'Swift' &&
          /^(associatedtype|deinit|fallthrough|fileprivate|guard|internal|nil|precedencegroup|repeat|rethrows|subscript|typealias)$/.test(
            id,
          )) ||
        /^(field|None|True|False|Self|Any|str|bool|float|list|dict|try|except|raise|lambda|yield|finally|and|or|not|then|while|elif|pass|assert|global|del|break|continue|with|nonlocal|do|defer|switch|where|inout|init|throws|throw|catch|protocol|extension|operator|mut|mod|use|crate|dyn|impl|pub|const|loop|move|unsafe|extern|fn|override|interface|extends|implements|abstract|protected|long|double|byte|short|char|void|boolean|class|type|from|object|private|var|self|int|return|is|func|let|struct|static|def|in|for|as|new|import|true|false|null|public|final|if|else|this|case|default|package|switch|enum|trait|ref|super|val|async|await)$/.test(
          id,
        )
      )
        id = 'field_' + id;
      if (t === 'Go' || t === 'C#') id = id[0]!.toUpperCase() + id.slice(1);
      if (used.has(id)) id += '_' + i;
      while (used.has(id)) id += '_';
      used.add(id);
      const raw = JSON.stringify(key);
      if (t === 'Python') return '    ' + id + ': ' + type + ' = field(metadata={"json": ' + raw + '})';
      if (t === 'Go') {
        if (!/^[a-zA-Z0-9_ .-]+$/.test(key) || key === '-') throw Error('This key cannot be represented in a Go JSON tag.');
        return '    ' + id + ' ' + type + ' \x60json:' + raw + '\x60';
      }
      if (t === 'Rust') return '    #[serde(rename = ' + raw + ')]\n    pub ' + id + ': ' + type + ',';
      if (t === 'C#')
        return (
          '    [System.Text.Json.Serialization.JsonPropertyName(' + raw + ')]\n    public ' + type + ' ' + id + ' { get; set; }'
        );
      if (t === 'Java')
        return '    @com.fasterxml.jackson.annotation.JsonProperty(' + raw + ')\n    public ' + type + ' ' + id + ';';
      if (t === 'Kotlin')
        return '    @com.google.gson.annotations.SerializedName(' + raw.replaceAll('$', '\\$') + ')\n    val ' + id + ': ' + type;
      keys.push('        case ' + id + ' = ' + raw);
      return '    let ' + id + ': ' + type;
    });
    const body = lines.join('\n');
    const append = (code: string) => [code, ...children].join('\n\n');
    if (t === 'Python')
      return append(
        (depth
          ? ''
          : 'from __future__ import annotations\nfrom dataclasses import dataclass, field\nfrom typing import Any\n\n') +
          '@dataclass\nclass ' +
          name +
          ':\n' +
          body,
      );
    if (t === 'Kotlin') return append('data class ' + name + '(\n' + lines.join(',\n') + '\n)');
    if (t === 'Java') {
      const inner = children.map((code) => code.replace(/^/gm, '    '));
      return 'public ' + (depth ? 'static ' : '') + 'class ' + name + ' {\n' + [body, ...inner].join('\n\n') + '\n}';
    }
    const start: Record<string, string> = {
      Go: 'type ' + name + ' struct',
      Swift: 'struct ' + name + ': Codable',
      Rust: '#[derive(serde::Serialize, serde::Deserialize)]\npub struct ' + name,
      'C#': 'public sealed class ' + name,
    };
    return append(
      start[t] +
        ' {\n' +
        body +
        (keys.length ? '\n    enum CodingKeys: String, CodingKey {\n' + keys.join('\n') + '\n    }' : '') +
        '\n}',
    );
  }
  return record(nodes, name, 0);
}

function optional(type: string, target: string) {
  if (target === 'Go') return '*' + type;
  if (target === 'Rust') return `Option<${type}>`;
  if (target === 'Python') return type + ' | None';
  return target === 'Java' ? type : type + '?';
}
