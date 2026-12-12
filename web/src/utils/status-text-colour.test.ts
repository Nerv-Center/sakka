// Text and icons in a status colour use its text token (--admin-success-text, --admin-warning-text,
// --admin-danger-text), which keeps 4.5:1 on the admin surfaces and 7:1 in high contrast. The plain status colours are
// for fills, borders and buttons: as text they measure 2.2:1 (warning) and 3.2:1 (success) on white, and 2.8:1
// (danger) on the dark surface.
import { readFileSync, readdirSync } from 'node:fs'
import { join, relative } from 'node:path'
import { describe, expect, it } from 'vitest'

const SRC = join(__dirname, '..')

function sourceFiles(dir: string): string[] {
  return readdirSync(dir, { withFileTypes: true }).flatMap(entry => {
    const path = join(dir, entry.name)
    if (entry.isDirectory()) return sourceFiles(path)
    return /\.(vue|css|ts)$/.test(entry.name) && !/\.test\.ts$/.test(entry.name) ? [path] : []
  })
}

const PLAIN_STATUS_TEXT = [
  // A UnoCSS text utility in a plain status colour.
  /\btext-admin-(?:success|warning|danger)(?:-strong)?(?![-\w])/g,
  // A CSS colour declaration (not border-color or background-color) in a plain status colour.
  /(?<![-\w])color\s*:\s*var\(--admin-(?:success|warning|danger)(?:-strong)?\)/g,
]

describe('status text colours', () => {
  it('no component draws text or icons in a plain status colour', () => {
    const uses: string[] = []
    for (const file of sourceFiles(SRC)) {
      const lines = readFileSync(file, 'utf8').split('\n')
      lines.forEach((line, index) => {
        for (const pattern of PLAIN_STATUS_TEXT) {
          for (const match of line.matchAll(pattern)) uses.push(`${relative(SRC, file)}:${index + 1} ${match[0]}`)
        }
      })
    }
    expect(uses).toEqual([])
  })
})
