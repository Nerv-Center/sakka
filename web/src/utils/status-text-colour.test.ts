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
import { ADMIN_TOKEN_NAMES } from './admin-tokens'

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

// Text in a fixed colour does not follow the admin theme: a Tailwind palette class or a literal CSS colour stays the
// same in dark mode and high contrast, and no palette test measures it. Text uses the admin text tokens instead
// (--admin-fg, --admin-muted and the status and accent -text tokens). Each exemption below draws on a fill the admin
// theme does not set.
const PALETTE_TEXT = /(?<![\w-])(?:[\w-]+:)*text-(?:red|rose|pink|fuchsia|purple|violet|indigo|blue|sky|cyan|teal|emerald|green|lime|yellow|amber|orange|stone|neutral|zinc|gray|slate)-\d{2,3}(?:\/\d+)?!?(?![\w-])/g

const FIXED_TEXT_FILES: Record<string, string> = {
  // Its named colour pills set their own dark and high contrast text; Badge.test.ts measures them.
  'components/ui/Badge.vue': 'named colour badges',
  // The post editor room stays light in every admin theme.
  'pages/editor/EditorDocument.vue': 'light-only editor room',
  'components/editor/EditorErrorBar.vue': 'light-only editor room',
  // A dark tooltip with its own syntax colours.
  'editor/codemirror-tooltip.css': 'fixed dark tooltip',
  // The editor preview draws the site's own content.
  'components/editor/preview.css': 'site preview',
  // The space rail is always dark (#0d2240).
  'kanri/HybridShell.vue': 'always-dark space rail',
  // The sign-in pages take the site theme's colours, not the admin palette.
  'components/auth/AuthShell.vue': 'site theme',
  // The page default text colour. The admin shell and the shared dialogs set --admin-fg; the light-only editor room
  // relies on this default.
  'base.css': 'page default',
}

/** Class strings in fixed colours by design: the text and the fill under it never change. */
const FIXED_TEXT_CLASSES = [
  // Baitai's job log: a dark log pane, 12:1.
  'bg-slate-900 text-slate-300',
]

/** Selectors whose literal colours draw content on a fixed fill rather than admin text. */
const FIXED_TEXT_SELECTORS = [
  /^\.fx-tile/, // AddonsPage effect preview tiles
  /\.visual-youtube-/, // the visual editor's YouTube card, on its dark gradient
  /\.ico\.homepage$/, // the theme page's homepage scope tile: Badge's teal colours, checked in ThemeDetailPage.test.ts
]

/** A literal colour in a `color` value; white and black on their own are allowed (text on a status or accent fill). */
function literalTextColour(value: string): boolean {
  const colour = value.replace(/\s*!important$/, '').trim()
  if (/^(?:#fff|#ffffff|#000|#000000|white|black)$/i.test(colour) || colour.startsWith('var(')) return false
  return /#[0-9a-f]{3,8}\b|\b(?:rgba?|hsla?)\(/i.test(colour)
}

describe('fixed text colours', () => {
  it('no component draws text in a Tailwind palette colour', () => {
    const uses: string[] = []
    for (const file of sourceFiles(SRC)) {
      const name = relative(SRC, file).replaceAll('\\', '/')
      if (FIXED_TEXT_FILES[name] || file.endsWith('.css')) continue
      readFileSync(file, 'utf8').split('\n').forEach((line, index) => {
        if (FIXED_TEXT_CLASSES.some(classes => line.includes(classes))) return
        for (const match of line.matchAll(PALETTE_TEXT)) uses.push(`${name}:${index + 1} ${match[0]}`)
      })
    }
    expect(uses).toEqual([])
  })

  it('no style rule draws text in a literal colour', () => {
    const uses: string[] = []
    for (const file of sourceFiles(SRC)) {
      const name = relative(SRC, file).replaceAll('\\', '/')
      if (FIXED_TEXT_FILES[name] || file.endsWith('.ts')) continue
      for (const { selectors, declarations } of cssRules(cssOf(file, readFileSync(file, 'utf8')))) {
        const colour = declarations.get('color')
        if (colour === undefined || !literalTextColour(colour)) continue
        const drawn = selectors.filter(selector => !FIXED_TEXT_SELECTORS.some(pattern => pattern.test(selector)))
        if (drawn.length) uses.push(`${name} ${drawn.join(', ')}: ${colour}`)
      }
    }
    expect(uses).toEqual([])
  })

  it('no text colour falls back from an admin token that is not defined', () => {
    // A fallback after an undefined token is the colour that is always drawn.
    const files = sourceFiles(SRC)
    const defined = new Set<string>()
    for (const file of files) {
      for (const match of readFileSync(file, 'utf8').matchAll(/(--admin-[\w-]+)\s*:|['"`](--admin-[\w-]+)['"`]/g)) defined.add(match[1] ?? match[2]!)
    }
    for (const name of ADMIN_TOKEN_NAMES) defined.add(`--${name}`)
    const uses: string[] = []
    for (const file of files) {
      if (file.endsWith('.ts')) continue
      for (const { selectors, declarations } of cssRules(cssOf(file, readFileSync(file, 'utf8')))) {
        const token = /^var\((--admin-[\w-]+)\s*,/.exec(declarations.get('color') ?? '')?.[1]
        if (token && !defined.has(token)) uses.push(`${relative(SRC, file).replaceAll('\\', '/')} ${selectors.join(', ')}: ${token}`)
      }
    }
    expect(uses).toEqual([])
  })
})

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
