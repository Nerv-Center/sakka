// Generate TypeBox contracts (web/src/api/generated/*.tb.ts) from the
// JSON Schemas the engine emits (engine/schema/*.json).
//
// Deterministic: same input -> byte-identical output, so CI can regenerate
// and `git diff --exit-code` the results. Do not hand-edit the outputs.
// Run via `pnpm gen:contracts` (or `just gen-api-schema` for the full
// Rust -> JSON -> TS chain).
import { schema2typebox } from 'schema2typebox'
import { mkdir, readdir, readFile, writeFile } from 'node:fs/promises'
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
for (const file of files) {
  const input = await readFile(join(schemaDir, file), 'utf8')
  const code = await schema2typebox({ input })
  const out = join(outDir, `${basename(file, '.json')}.tb.ts`)
  await writeFile(out, code)
  console.log(`generated ${basename(out)}`)
}
