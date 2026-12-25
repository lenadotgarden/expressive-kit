// Generates the TypeScript types of an app's commands from the JSON Schemas of its command registry.
//
//   node gen-types.mjs --package counter-domain --out src/generated/types.ts          write
//   node gen-types.mjs --package counter-domain --out src/generated/types.ts --check  fail (exit 1) when stale (CI drift check)
//   node gen-types.mjs --from schemas.json --out ...                                   read the schema document from a file
//
// The package must contain `examples/schemas.rs`: `println!("{}", kit_registry::schema_document::<MyDomain>());`
// and a `schemars` feature. A tiny in-repo generator on purpose: the schemars 1.x output uses a small subset of JSON Schema.
import { spawnSync } from 'node:child_process';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const argv = process.argv.slice(2);
const opt = (n, d) => (argv.includes(`--${n}`) ? argv[argv.indexOf(`--${n}`) + 1] : d);
const check = argv.includes('--check');
const from = opt('from');
const pkg = opt('package');
const out = resolve(opt('out', 'src/generated/types.ts'));
const findRoot = (dir) => {
  for (let d = dir; d !== dirname(d); d = dirname(d)) {
    if (existsSync(resolve(d, 'Cargo.toml')) && /^\[workspace\]/m.test(readFileSync(resolve(d, 'Cargo.toml'), 'utf8'))) return d;
  }
  throw new Error('no cargo workspace found above ' + dir);
};
const root = resolve(opt('root', findRoot(process.cwd())));

function loadSchemas() {
  if (from) return JSON.parse(readFileSync(from, 'utf8'));
  if (!pkg) throw new Error('--package <crate> (or --from <file>) is required');
  const r = spawnSync(
    'cargo',
    ['run', '-q', '-p', pkg ?? '', '--example', 'schemas', '--features', 'schemars'],
    {
      cwd: root,
      encoding: 'utf8',
      maxBuffer: 64 << 20,
    },
  );
  if (r.status !== 0) {
    console.error(r.stderr);
    throw new Error('cargo run --example schemas failed (is the Rust toolchain on PATH?)');
  }
  return JSON.parse(r.stdout);
}

const IDENT = /^[A-Za-z_$][A-Za-z0-9_$]*$/;
const key = (k) => (IDENT.test(k) ? k : JSON.stringify(k));
const refName = (r) => r.replace('#/$defs/', '');
const doc = (d, ind) => {
  if (!d) return '';
  const text = d
    .replace(/\*\//g, '*\\/')
    .split('\n')
    .map((l) => l.trimEnd());
  if (text.length === 1) return `${ind}/** ${text[0]} */\n`;
  return `${ind}/**\n${text.map((l) => `${ind} * ${l}`.trimEnd()).join('\n')}\n${ind} */\n`;
};

function prim(t, s, ind) {
  switch (t) {
    case 'string':
      return 'string';
    case 'integer':
    case 'number':
      return 'number';
    case 'boolean':
      return 'boolean';
    case 'null':
      return 'null';
    case 'array': {
      if (s.prefixItems) return `[${s.prefixItems.map((x) => ts(x, ind)).join(', ')}]`;
      const it = s.items ? ts(s.items, ind) : 'unknown';
      return /[|&]/.test(it) ? `(${it})[]` : `${it}[]`;
    }
    case 'object':
      return obj(s, ind);
    default:
      return 'unknown';
  }
}

function obj(s, ind) {
  const props = s.properties;
  if (!props) {
    if (s.additionalProperties && typeof s.additionalProperties === 'object') {
      return `Record<string, ${ts(s.additionalProperties, ind)}>`;
    }
    return 'Record<string, unknown>';
  }
  const req = new Set(s.required ?? []);
  const inner = `${ind}  `;
  let body = '';
  for (const [k, v] of Object.entries(props)) {
    body += `${doc(v.description, inner)}${inner}${key(k)}${req.has(k) ? '' : '?'}: ${ts(v, inner)};\n`;
  }
  return `{\n${body}${ind}}`;
}

function ts(s, ind = '') {
  if (s === true || s === undefined) return 'unknown';
  if (s.$ref) return refName(s.$ref);
  if ('const' in s) return JSON.stringify(s.const);
  if (s.enum) return s.enum.map((v) => JSON.stringify(v)).join(' | ');
  if (s.oneOf || s.anyOf) {
    const parts = [...new Set((s.oneOf ?? s.anyOf).map((x) => ts(x, ind)))];
    return parts.join(' | ');
  }
  if (s.allOf) return s.allOf.map((x) => ts(x, ind)).join(' & ');
  if (Array.isArray(s.type)) return [...new Set(s.type.map((t) => prim(t, s, ind)))].join(' | ');
  if (s.type) return prim(s.type, s, ind);
  if (s.properties) return obj(s, ind);
  return 'unknown';
}

function main() {
  const schemas = loadSchemas();
  const defs = new Map();
  const claim = (name, schema, where) => {
    const j = JSON.stringify(schema);
    if (defs.has(name) && defs.get(name).j !== j)
      throw new Error(`conflicting definitions of ${name} (${where})`);
    defs.set(name, { schema, j });
  };
  const cmds = [];
  for (const c of schemas.commands) {
    const io = {};
    for (const side of ['input', 'output']) {
      const { $defs = {}, $schema: _s, ...rest } = c[side];
      for (const [n, d] of Object.entries($defs)) claim(n, d, `${c.name}.${side}`);
      const title = rest.title;
      if (!title) throw new Error(`${c.name}.${side} has no title`);
      rest.title = undefined;
      claim(title, JSON.parse(JSON.stringify(rest)), `${c.name}.${side}`);
      io[side] = title;
    }
    cmds.push({ name: c.name, scope: c.scope, description: c.description, ...io });
  }
  let text =
    `// AUTO-GENERATED by @kit/engine-loader gen-types.mjs from the command registry's JSON Schemas. Do not edit.\n// Regenerate: npm run gen:types   (CI runs --check)\n\n`;
  for (const name of [...defs.keys()].sort()) {
    const { schema } = defs.get(name);
    const d = doc(schema.description, '');
    if (schema.type === 'object' && schema.properties && !schema.oneOf && !schema.anyOf) {
      text += `${d}export interface ${name} ${obj(schema, '')}\n\n`;
    } else {
      text += `${d}export type ${name} = ${ts(schema)};\n\n`;
    }
  }
  text +=
    '/** Every registry command with its scope and typed input/output. */\nexport interface CommandMap {\n';
  for (const c of cmds) {
    text += `${doc(c.description, '  ')}  ${c.name}: { scope: '${c.scope}'; input: ${c.input}; output: ${c.output} };\n`;
  }
  text +=
    "}\n\n/** Typed helpers bound to this app (use with `Engine<CommandMap>`). */\nexport type CommandName = keyof CommandMap;\nexport type Input<N extends CommandName> = CommandMap[N]['input'];\nexport type Output<N extends CommandName> = CommandMap[N]['output'];\n\n";
  text += "export const COMMAND_SCOPES: Readonly<Record<CommandName, 'read' | 'write' | 'admin'>> = {\n";
  for (const c of cmds) text += `  ${c.name}: '${c.scope}',\n`;
  text += '};\n';

  if (check) {
    const cur = existsSync(out) ? readFileSync(out, 'utf8') : '';
    if (cur !== text) {
      console.error(
        `${out} is stale: run \`npm run gen:types\` and commit it.`,
      );
      process.exit(1);
    }
    console.log(`types up to date (${cmds.length} commands, ${defs.size} types)`);
  } else {
    writeFileSync(out, text);
    console.log(`wrote ${out} (${cmds.length} commands, ${defs.size} types)`);
  }
}
main();
