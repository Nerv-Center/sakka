// Generate TypeBox contracts (web/src/api/generated/*.tb.ts) from the
// JSON Schemas the engine emits (engine/schema/*.json).
//
// Deterministic: same input -> byte-identical output, so CI can regenerate
// and `git diff --exit-code` the results. Do not hand-edit the outputs.
// Run via `pnpm gen:contracts` (or `just gen-api-schema` for the full
// Rust -> JSON -> TS chain).
// @sinclair/typebox + schema2typebox are exact-pinned: a version bump can change the emitted format and would spuriously trip the staleness gate.
import { schema2typebox } from 'schema2typebox'
import { mkdir, readdir, readFile, unlink, writeFile } from 'node:fs/promises'
import { join, basename } from 'node:path'
import { fileURLToPath } from 'node:url'

const webDir = fileURLToPath(new URL('..', import.meta.url))
const schemaDir = join(webDir, '..', 'engine', 'schema')
const outDir = join(webDir, 'src', 'api', 'generated')

const files = (await readdir(schemaDir)).filter(f => f.endsWith('.json')).sort()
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
  const input = await readFile(join(schemaDir, file), 'utf8')
  const code = await schema2typebox({ input })
  const stem = basename(file, '.json')
  await writeFile(join(outDir, `${stem}.tb.ts`), code)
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
await writeFile(join(outDir, 'index.ts'), barrel)
console.log('generated index.ts')
