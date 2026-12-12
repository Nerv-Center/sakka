// Text and icons in a status colour use its text token (--admin-success-text, --admin-warning-text,
// --admin-danger-text), which keeps 4.5:1 on the admin surfaces and 7:1 in high contrast. The plain status colours are
// for fills, borders and buttons: as text they measure 2.2:1 (warning) and 3.2:1 (success) on white, and 2.8:1
// (danger) on the dark surface.
//
// Text on the accent tint (--admin-accent-soft: selected items, active navigation, highlighted options) uses
// --admin-accent-text. The plain accent measures 3.1 to 3.8:1 on the tint in dark mode and 6.5:1 in high contrast
// light.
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

/** The CSS in a source file: a .css file whole, or a .vue file's <style> blocks, with comments blanked out. */
function cssOf(file: string, text: string): string {
  const css = file.endsWith('.css') ? text : [...text.matchAll(/<style\b[^>]*>([\s\S]*?)<\/style>/g)].map(match => match[1]).join('\n')
  return css.replace(/\/\*[\s\S]*?\*\//g, comment => comment.replace(/[^\n]/g, ' '))
}

/** A selector list split at its top-level commas, so `:is(.a, .b)` stays whole. */
function splitSelectors(prelude: string): string[] {
  const selectors: string[] = []
  let depth = 0
  let start = 0
  for (let i = 0; i < prelude.length; i++) {
    if (prelude[i] === '(') depth++
    else if (prelude[i] === ')') depth--
    else if (prelude[i] === ',' && depth === 0) { selectors.push(prelude.slice(start, i)); start = i + 1 }
  }
  selectors.push(prelude.slice(start))
  return selectors.map(selector => selector.replace(/\s+/g, ' ').trim())
}

/** Every style rule's selectors and declarations, including the rules inside @media and @container blocks. */
function cssRules(css: string): { selectors: string[]; declarations: Map<string, string> }[] {
  const rules: { selectors: string[]; declarations: Map<string, string> }[] = []
  const open: { prelude: string; start: number }[] = []
  let last = 0
  for (let i = 0; i < css.length; i++) {
    const char = css[i]
    if (char === '{') {
      open.push({ prelude: css.slice(last, i).trim(), start: i + 1 })
      last = i + 1
    } else if (char === '}') {
      const block = open.pop()
      last = i + 1
      const body = block ? css.slice(block.start, i) : ''
      if (!block || block.prelude.startsWith('@') || body.includes('{')) continue
      const declarations = new Map<string, string>()
      for (const declaration of body.split(';')) {
        const colon = declaration.indexOf(':')
        if (colon > 0) declarations.set(declaration.slice(0, colon).trim(), declaration.slice(colon + 1).trim())
      }
      rules.push({ selectors: splitSelectors(block.prelude), declarations })
    } else if (char === ';') {
      last = i + 1
    }
  }
  return rules
}

const TINT_BACKGROUND = /^var\(--admin-accent-soft\b/
const ACCENT_COLOUR = /^var\(--admin-accent\s*[,)]/

/** Selectors in `css` that draw the plain accent as text on the accent tint, set on the same selector or an ancestor. */
function accentOnTintSelectors(css: string): string[] {
  const styles = new Map<string, { tint: boolean; background: boolean; accentText: boolean }>()
  for (const { selectors, declarations } of cssRules(css)) {
    const background = declarations.get('background') ?? declarations.get('background-color')
    const colour = declarations.get('color')
    for (const selector of selectors) {
      const style = styles.get(selector) ?? { tint: false, background: false, accentText: false }
      if (background !== undefined) style.background = true
      if (background !== undefined && TINT_BACKGROUND.test(background)) style.tint = true
      if (colour !== undefined && ACCENT_COLOUR.test(colour)) style.accentText = true
      styles.set(selector, style)
    }
  }
  const tinted = [...styles].filter(([, style]) => style.tint).map(([selector]) => selector)
  return [...styles]
    .filter(([selector, style]) => style.accentText
      && (style.tint || (!style.background && tinted.some(ancestor => selector.startsWith(`${ancestor} `)))))
    .map(([selector]) => selector)
}

/** Whether a class list puts the plain accent text on the accent tint in the same state (base, or one variant). */
function accentOnTintClasses(classes: string): boolean {
  const variants = { tint: new Set<string>(), text: new Set<string>() }
  for (const token of classes.split(/\s+/)) {
    const match = /^((?:[\w-]+:)*)(bg-admin-accent-soft|text-admin-accent)$/.exec(token)
    if (match) variants[match[2] === 'bg-admin-accent-soft' ? 'tint' : 'text'].add(match[1]!)
  }
  return [...variants.tint].some(tint => [...variants.text].some(text => tint === text || tint === '' || text === ''))
}

/** Static class attributes, and quoted strings in templates and scripts (bound classes). */
const CLASS_STRINGS = /(?<![:\w-])class="([^"]*)"|'([^'\n]*)'|`([^`]*)`/g

describe('accent text colour', () => {
  it('no component draws the plain accent as text on the accent tint', () => {
    const uses: string[] = []
    for (const file of sourceFiles(SRC)) {
      const text = readFileSync(file, 'utf8')
      for (const selector of accentOnTintSelectors(cssOf(file, text))) uses.push(`${relative(SRC, file)} ${selector}`)
      if (file.endsWith('.css')) continue
      for (const match of text.matchAll(CLASS_STRINGS)) {
        const classes = match[1] ?? match[2] ?? match[3] ?? ''
        if (accentOnTintClasses(classes)) {
          const line = text.slice(0, match.index).split('\n').length
          uses.push(`${relative(SRC, file)}:${line} ${classes.replace(/\s+/g, ' ').trim()}`)
        }
      }
    }
    expect(uses).toEqual([])
  })
})
