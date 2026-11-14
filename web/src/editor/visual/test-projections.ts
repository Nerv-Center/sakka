// Test-only: real parser projections from the Rust crate's fixture file.
// Regenerate them with SAKKA_UPDATE_PROJECTION_FIXTURES=1 cargo test -p sakka-editor-syntax --locked -- fixture
import { readFileSync } from 'node:fs'
import { dirname, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { inlineNodes } from './projection'
import { isProjection } from './projection-validation'
import { flattenTables } from './table-projection'
import type { LiteralMap, Projection } from './types'

const fixturePath = resolve(dirname(fileURLToPath(import.meta.url)), '../../../../engine/crates/sakka-editor-syntax/tests/data/projection-fixtures.json')
const encoder = new TextEncoder(), decoder = new TextDecoder('utf-8', { fatal: true })
const shorthands: Record<string, string> = { '...': '…', '~': ' ', '-': '−', '--': '–', '---': '—', '-?': '­' }

/** The named entry's body and its projection, exactly as the parser produced it. */
export function projectionFixture(name: string): { body: string; projection: Projection } {
  const entries = JSON.parse(readFileSync(fixturePath, 'utf8')) as { name: string; body: string; projection: unknown }[]
  const entry = entries.find(item => item.name === name)
  if (!entry) throw new Error(`no projection fixture named ${name}`)
  if (!isProjection(entry.projection)) throw new Error(`projection fixture ${name} is not a valid projection`)
  return { body: entry.body, projection: entry.projection }
}

/** Every literal run's raw bytes decode through its maps to exactly its text. */
export function runsMatchBody(projection: Projection, body: string): boolean {
  const bytes = encoder.encode(body)
  if (bytes.length !== projection.byteLength) return false
  for (const node of flattenTables(projection).projection.nodes) {
    if (node.kind !== 'editable') continue
    for (const run of inlineNodes(node)) {
      if (run.kind !== 'text') continue
      let raw = run.range.from, display = 0
      for (const map of run.maps) {
        if (map.range.from !== raw || map.display.from !== display || map.range.to < raw || map.range.to > bytes.length) return false
        let source: string
        try { source = decoder.decode(bytes.subarray(map.range.from, map.range.to)) } catch { return false }
        if (decode(map, source) !== run.text.slice(map.display.from, map.display.to)) return false
        raw = map.range.to; display = map.display.to
      }
      if (raw !== run.range.to || display !== run.text.length) return false
    }
  }
  return true
}

function decode(map: LiteralMap, source: string): string | undefined {
  if (map.kind === 'identity') return source
  if (map.kind === 'space') return source.length && source.trim() === '' ? ' ' : undefined
  if (shorthands[source]) return shorthands[source]
  const unicode = /^\\u\{([0-9a-fA-F]+)\}$/.exec(source)
  if (unicode) {
    const point = Number.parseInt(unicode[1]!, 16)
    return point <= 0x10ffff && !(point >= 0xd800 && point <= 0xdfff) ? String.fromCodePoint(point) : undefined
  }
  return source.startsWith('\\') && [...source].length === 2 ? source.slice(1) : undefined
}
