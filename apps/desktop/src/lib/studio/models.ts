import { type JsonNode } from '../exact_json';
import type { Options } from './document';

const mappings = {
  Python: ['str', 'bool', 'int', 'float', 'list[Any]', 'dict[str, Any]', 'Any'],
  Go: ['string', 'bool', 'int64', 'float64', '[]any', 'map[string]any', 'any'],
  Rust: ['String', 'bool', 'i64', 'f64', 'Vec<serde_json::Value>', 'serde_json::Value', 'serde_json::Value'],
  'C#': ['string', 'bool', 'long', 'double', 'object[]', 'object', 'object'],
  Java: ['String', 'Boolean', 'Long', 'Double', 'Object[]', 'Object', 'Object'],
  Kotlin: ['String', 'Boolean', 'Long', 'Double', 'List<Any?>', 'Map<String, Any?>', 'Any'],
  Swift: ['String', 'Bool', 'Int64', 'Double', '[JSONValue]', '[String: JSONValue]', 'JSONValue'],
};
/** Untyped values that keep the digits of a number as they were written. */
const asWritten: Record<string, string> = {
  Go: 'json.RawMessage',
  Rust: 'Box<serde_json::value::RawValue>',
  Kotlin: 'com.google.gson.JsonElement',
};
/** Swift has no type of its own for any JSON value. Whole numbers stay whole, and a Decimal holds 38 digits. */
const swiftValue = `enum JSONValue: Codable {
    case null
    case bool(Bool)
    case integer(Int64)
    case number(Decimal)
    case string(String)
    case array([JSONValue])
    case object([String: JSONValue])

    init(from decoder: Decoder) throws {
        let value = try decoder.singleValueContainer()
        if value.decodeNil() {
            self = .null
        } else if let item = try? value.decode(Bool.self) {
            self = .bool(item)
        } else if let item = try? value.decode(Int64.self) {
            self = .integer(item)
        } else if let item = try? value.decode(Decimal.self) {
            self = .number(item)
        } else if let item = try? value.decode(String.self) {
            self = .string(item)
        } else if let item = try? value.decode([JSONValue].self) {
            self = .array(item)
        } else {
            self = .object(try value.decode([String: JSONValue].self))
        }
    }

    func encode(to encoder: Encoder) throws {
        var value = encoder.singleValueContainer()
        switch self {
        case .null: try value.encodeNil()
        case .bool(let item): try value.encode(item)
        case .integer(let item): try value.encode(item)
        case .number(let item): try value.encode(item)
        case .string(let item): try value.encode(item)
        case .array(let item): try value.encode(item)
        case .object(let item): try value.encode(item)
        }
    }
}`;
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
    (t === 'Swift' && /^(CodingKey|JSONValue|Decimal|Decoder|Encoder)$/.test(name)) ||
    /^(String|Int|Int64|Bool|Boolean|Double|Long|Object|List|Map|Any|Self|Type|Codable|Optional|CodingKeys|Vec|Option|Serialize|Deserialize|System)$/.test(
      name,
    )
  )
    throw Error('Choose a distinct model name starting with a capital letter.');
  const types = mappings[t as keyof typeof mappings];
  // Go and Gson decode untyped numbers as doubles. serde_json can also fall back to a double beyond 64 bits.
  function rounds(value: JsonNode): boolean {
    if (value.kind === 'array') return value.items.some(rounds);
    if (value.kind === 'object') return value.entries.some(([, child]) => rounds(child));
    if (value.kind !== 'number' || !/^-?\d{16,}$/.test(value.text)) return false;
    const range = integerRange(value.text);
    return range === 'large' || (t !== 'Rust' && range === 'int64');
  }
  const tooLong = (value: JsonNode): boolean => {
    if (value.kind === 'array') return value.items.some(tooLong);
    if (value.kind === 'object') return value.entries.some(([, child]) => tooLong(child));
    return value.kind === 'number' && /^-?\d{39,}$/.test(value.text);
  };
  let helper = false;
  /** The usual untyped name, or one that keeps the digits as written where the usual one would round them. */
  function untyped(values: JsonNode[], usual: string) {
    if (t === 'Swift') {
      if (values.some(tooLong)) throw Error('An integer has more than 38 digits. Choose Python or Java.');
      helper = true;
      return usual;
    }
    const exact = asWritten[t];
    if (!exact || !values.some(rounds)) return usual;
    helper = true;
    return exact;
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
      if (!first || values.some((v) => v.kind !== first.kind)) return untyped(values, types[6]!);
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
        if (!o.nested || !values.some((v) => v.kind === 'object' && v.entries.length)) return untyped(values, types[5]!);
        children.push(record(values, child, level));
        return child;
      }
      const items = values.flatMap((v) => (v.kind === 'array' ? v.items : []));
      let item = infer(items, child, level + 1);
      if (items.some((v) => v.kind === 'null')) item = optional(item, t);
      if (t === 'Go') return '[]' + item;
      if (t === 'Rust') return `Vec<${item}>`;
      if (t === 'Python') return `list[${item}]`;
      if (t === 'Swift') return `[${item}]`;
      if (t === 'Kotlin') return `List<${item}>`;
      return item + '[]';
    }
    // Kotlin makes one getter name from a field name, whatever the case of its first letter. Every object has getClass.
    const taken = (id: string) => (t === 'Kotlin' ? id[0]!.toUpperCase() + id.slice(1) : id);
    const used = new Set([name, 'field', 'CodingKeys', 'Class'].map(taken));
    let slots = 2 + Math.ceil(fields.length / 32);
    const keys: string[] = [];
    const lines = fields.map(([key, samples], i) => {
      if (key.length > 256 || /[\x00-\x1f\u2028\u2029]|\p{Cs}/u.test(key))
        throw Error('Use short keys without control characters.');
      let type = infer(samples, childName(name, key, i), depth + 1);
      if (samples.length < nodes.length || samples.some((v) => v.kind === 'null')) type = optional(type, t);
      let id = key.replace(/[^a-zA-Z0-9_]/g, '_');
      if (
        !/^[A-Za-z]/.test(id) ||
        (t === 'Rust' && /^(become|box|gen|macro|match|priv|typeof|unsized|virtual)$/.test(id)) ||
        (t === 'Java' && /^(goto|instanceof|native|strictfp|synchronized|transient|volatile)$/.test(id)) ||
        (t === 'Kotlin' && /^(fun|typealias|typeof|when)$/.test(id)) ||
        (t === 'Swift' &&
          /^(Protocol|Type|associatedtype|deinit|fallthrough|fileprivate|guard|internal|nil|precedencegroup|repeat|rethrows|subscript|typealias)$/.test(
            id,
          )) ||
        /^(field|None|True|False|Self|Any|str|bool|float|list|dict|try|except|raise|lambda|yield|finally|and|or|not|then|while|elif|pass|assert|global|del|break|continue|with|nonlocal|do|defer|switch|where|inout|init|throws|throw|catch|protocol|extension|operator|mut|mod|use|crate|dyn|impl|pub|const|loop|move|unsafe|extern|fn|override|interface|extends|implements|abstract|protected|long|double|byte|short|char|void|boolean|class|type|from|object|private|var|self|int|return|is|func|let|struct|static|def|in|for|as|new|import|true|false|null|public|final|if|else|this|case|default|package|switch|enum|trait|ref|super|val|async|await)$/.test(
          id,
        )
      )
        id = 'field_' + id;
      if (t === 'Go' || t === 'C#') id = id[0]!.toUpperCase() + id.slice(1);
      // A property of this name would hide the method that every C# object has.
      if (t === 'C#' && /^(Equals|Finalize|GetHashCode|GetType|MemberwiseClone|ReferenceEquals|ToString)$/.test(id))
        id = 'Field_' + id;
      if (used.has(taken(id))) id += '_' + i;
      while (used.has(taken(id))) id += '_';
      used.add(taken(id));
      slots += type === 'Long' || type === 'Double' ? 2 : 1;
      const raw = JSON.stringify(key);
      if (t === 'Python') return '    ' + id + ': ' + type + ' = field(metadata={"json": ' + raw + '})';
      if (t === 'Go') {
        if (!/^[\p{L}\p{Nd}!#$%&()*+\-./:;<=>?@[\]^_{|}~ ]+$/u.test(key) || key === '-')
          throw Error('This key cannot be represented in a Go JSON tag.');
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
    // A constructor of the Java virtual machine has 255 places. A long or a double takes two.
    if (t === 'Kotlin' && slots > 255)
      throw Error('A Kotlin data class cannot hold this many fields. Choose Java or a smaller subtree.');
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
  const code = record(nodes, name, 0);
  if (helper && t === 'Go') return 'import "encoding/json"\n\n' + code;
  return helper && t === 'Swift' ? 'import Foundation\n\n' + code + '\n\n' + swiftValue : code;
}

function optional(type: string, target: string) {
  if (target === 'Go') return '*' + type;
  if (target === 'Rust') return `Option<${type}>`;
  if (target === 'Python') return type + ' | None';
  return target === 'Java' ? type : type + '?';
}
