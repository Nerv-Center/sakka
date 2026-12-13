// Badge and tag chip fills mix their colour into the surface colour, so a badge draws the same opaque fill on a plain
// row, a hovered or selected row and a thumbnail. The palette tests (badge-test-fixtures.ts) check the text against
// that fill. A fill mixed into transparent shows the row under it: on the accent tint of a hovered Posts row the
// text fell under 4.5:1 in light and dark mode and under 7:1 in high contrast.
import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'
import { STATUS_TINTS } from './badge-test-fixtures'

const COMPONENTS = join(__dirname, '..', 'components')

/** The components that draw badge and chip fills, and the selectors of their badge rules. */
const BADGE_RULES = [
  { file: 'ui/Badge.vue', selector: /\.badge--/ },
  { file: 'content/PostTable.vue', selector: /\.post-tag/ },
  { file: 'ui/FilterPill.vue', selector: /\.filter-pill--/ },
]

describe('badge fills', () => {
  it('mix into the surface colour', () => {
    const fills: string[] = []
    for (const { file, selector } of BADGE_RULES) {
      readFileSync(join(COMPONENTS, file), 'utf8').split('\n').forEach((line, index) => {
        if (!selector.test(line)) return
        for (const match of line.matchAll(/(?<![-\w])background(?:-color)?\s*:\s*(color-mix\([^;]*?\))\s*[;}]/g)) {
          if (!match[1]!.endsWith(', var(--admin-surface))')) fills.push(`${file}:${index + 1} ${match[1]}`)
        }
      })
    }
    expect(fills).toEqual([])
  })

  it('of the UnoCSS status tints are the fills the palette tests measure', () => {
    const config = readFileSync(join(__dirname, '..', '..', 'uno.config.ts'), 'utf8')
    for (const { colour, fill, percent } of STATUS_TINTS) {
      const status = colour.replace(/^admin-|-soft$/g, '')
      const block = new RegExp(`\\b${status}: \\{([^}]*)\\}`).exec(config)?.[1] ?? ''
      expect(block, colour).toContain(`soft: 'color-mix(in srgb, var(--${fill}) ${percent}%, var(--admin-surface))'`)
    }
  })
})
