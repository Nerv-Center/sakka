// Generate TypeBox contracts (web/src/api/generated/*.tb.ts) from the
// JSON Schemas the engine emits (engine/schema/*.json).
//
// Deterministic: same input -> byte-identical output, so CI can regenerate
// and `git diff --exit-code` the results. Do not hand-edit the outputs.
// Run via `pnpm gen:contracts` (or `just gen-api-schema` for the full
// Rust -> JSON -> TS chain).
// @sinclair/typebox + schema2typebox are exact-pinned: a version bump can change the emitted format and would spuriously trip the staleness gate.
import { schema2typebox } from 'schema2typebox'
import { mkdir, readdir, readFile, unlink } from 'node:fs/promises'
import { join, basename } from 'node:path'
import { fileURLToPath } from 'node:url'
import { normalizeSchema } from './schema-contracts.mjs'
import { hasRecursiveReferences, recursiveContract } from './recursive-contracts.mjs'
import { pureContracts } from './pure-contracts.mjs'
import { writeIfChanged } from './write-if-changed.mjs'

const webDir = fileURLToPath(new URL('..', import.meta.url))
const schemaDir = join(webDir, '..', 'engine', 'schema')
const outDir = join(webDir, 'src', 'api', 'generated')

// `.meta.json` files are plain data artifacts (e.g. the settings manifest),
// not JSON-Schema documents - schema2typebox would choke on their shape, so
// they're excluded here and handled by their own step below.
const files = (await readdir(schemaDir)).filter(f => f.endsWith('.json') && !f.endsWith('.meta.json')).sort()
if (files.length === 0) {
  console.error(`No schemas found in ${schemaDir} - run the engine emitter first (just gen-api-schema).`)
  process.exit(1)
}

await mkdir(outDir, { recursive: true })

// Remove orphans: a .tb.ts whose schema root was deleted must not linger
// (it would keep a dead contract importable from the barrel forever).
const expected = new Set(files.map(f => `${basename(f, '.json')}.tb.ts`))
for (const stale of (await readdir(outDir)).filter(f => f.endsWith('.tb.ts') && !expected.has(f))) {
  await unlink(join(outDir, stale))
  console.log(`removed orphan ${stale}`)
}

const names = []
for (const file of files) {
  const input = JSON.stringify(normalizeSchema(JSON.parse(await readFile(join(schemaDir, file), 'utf8'))))
  const normalized = JSON.parse(input)
  const code = hasRecursiveReferences(normalized)
    ? recursiveContract(normalized)
    : await schema2typebox({ input })
  const stem = basename(file, '.json')
  await writeIfChanged(join(outDir, `${stem}.tb.ts`), pureContracts(code))
  // Export name = the schema's title (PascalCase root struct name).
  const title = JSON.parse(input).title
  names.push({ stem, title })
  console.log(`generated ${stem}.tb.ts`)
}

// The barrel is generated too, so adding/removing a root cannot silently
// drift from the exports - the staleness gate covers the whole directory.
const barrel = [
  '// Barrel for the GENERATED API contracts. Everything in this directory',
  '// (including this file) is produced by `just gen-api-schema`',
  '// (schemars -> JSON Schema -> schema2typebox) and committed; CI fails if',
  '// it is stale. Do not edit - change the Rust struct and regenerate.',
  '//',
  '// Each name is both a runtime TypeBox schema (for Value.Check) and a TS',
  '// type (via Static<>) - import whichever facet you need.',
  ...names.map(({ stem, title }) => `export { ${title} } from './${stem}.tb'`),
  '',
].join('\n')
await writeIfChanged(join(outDir, 'index.ts'), barrel)
console.log('generated index.ts')

// Settings manifest metadata: a flat data array, not a JSON-Schema document,
// so it bypasses schema2typebox and the barrel entirely - one fixed-name
// file, generated straight from the engine's settings_manifest.meta.json.
// Not re-exported from index.ts: the barrel's own doc comment scopes it to
// schemars -> TypeBox contracts, and this artifact isn't one: import it
// directly from './settings-manifest'.
const manifestMetaPath = join(schemaDir, 'settings_manifest.meta.json')
let manifestEntries
try {
  manifestEntries = JSON.parse(await readFile(manifestMetaPath, 'utf8'))
} catch (err) {
  console.error(`Cannot read ${manifestMetaPath} - run the engine emitter first (just gen-api-schema). ${err.message}`)
  process.exit(1)
}

// `flags`, `type`, `legacy_field` and `inherits_instance` are cast to
// fixed, uniform TS shapes INLINE, rather than left for the outer
// `as const` to infer per-entry. Reason: `as const` narrows every
// array/object to its most specific literal shape, and manifest entries
// differ in `flags` length, in which `type` keys are present (some have
// `max`, some don't; some have `allowed`, some don't), and in whether
// `legacy_field`/`inherits_instance` are present at all - so plain
// `JSON.stringify(...) as const` makes `(typeof SETTINGS_MANIFEST)[number]`
// a union of ~90 structurally distinct shapes. Generic access across that
// union then breaks in ways that are easy to trigger and hard to diagnose:
// `entry.flags.includes(x)` fails to typecheck (a union that includes the
// empty tuple `readonly []` infers `x: never`), and both
// `entry.type.max` and `entry.legacy_field` error "does not exist" for
// whichever union members don't happen to carry that key. All of these
// failure modes were reproduced against this exact generator's output
// before this fix landed - see settings-manifest.test.ts's generic-iteration
// cases (legacy_field -> key map, secret-flag filter, inherits_instance
// filter). Casting these four fields to fixed shapes keeps `key`/`scope`/
// `section` precisely literal-typed per entry - still narrowed by the
// outer `as const`, so `SettingScope` stays a real union - while making
// every other field safe to filter/index generically.
const tsType = t => {
  const fields = [`kind: ${JSON.stringify(t.kind)}`]
  if (t.allowed !== undefined) fields.push(`allowed: ${JSON.stringify(t.allowed)}`)
  if (t.max !== undefined) fields.push(`max: ${JSON.stringify(t.max)}`)
  if (t.min !== undefined) fields.push(`min: ${JSON.stringify(t.min)}`)
  return `{ ${fields.join(', ')} } as SettingsManifestType`
}
// `field` is either present in the source JSON (a string) or absent
// (undefined after JSON.parse) - either way, the generated key is always
// written, so every entry shares one key set.
const tsOptionalString = value => `${value !== undefined ? JSON.stringify(value) : 'undefined'} as string | undefined`
const tsEntry = e => {
  const fields = [
    `key: ${JSON.stringify(e.key)}`,
    `scope: ${JSON.stringify(e.scope)}`,
    `section: ${JSON.stringify(e.section)}`,
    `type: ${tsType(e.type)}`,
    `flags: ${JSON.stringify(e.flags)} as readonly string[]`,
    `legacy_field: ${tsOptionalString(e.legacy_field)}`,
    `inherits_instance: ${tsOptionalString(e.inherits_instance)}`,
  ]
  return `  { ${fields.join(', ')} },`
}

const manifestTs = [
  '// AUTO-GENERATED from the engine settings manifest — do not edit.',
  '// Regenerate with `just gen-api-schema` (schema_export::export::export_settings_manifest -> this file).',
  '',
  '// The full kind taxonomy from engine settings_manifest.rs::SettingType. A',
  '// Rust-side variant added without a matching arm here fails `pnpm build`',
  '// (the embedded literal below stops being assignable to SettingsManifestKind)',
  '// rather than drifting silently.',
  "export type SettingsManifestKind = 'bool' | 'uint' | 'int' | 'float' | 'str' | 'enum' | 'json'",
  'export interface SettingsManifestType {',
  '  readonly kind: SettingsManifestKind',
  '  readonly allowed?: readonly string[]',
  '  readonly max?: number',
  '  readonly min?: number',
  '}',
  '',
  'export const SETTINGS_MANIFEST = [',
  ...manifestEntries.map(tsEntry),
  '] as const',
  '',
  'export type SettingsManifestEntry = (typeof SETTINGS_MANIFEST)[number]',
  "export type SettingScope = SettingsManifestEntry['scope']",
  '',
].join('\n')
await writeIfChanged(join(outDir, 'settings-manifest.ts'), manifestTs)
console.log('generated settings-manifest.ts')
