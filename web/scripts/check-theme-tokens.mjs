#!/usr/bin/env node
// web/scripts/check-theme-tokens.mjs
//
// Guards against two ways the admin theme gets hardcoded and silently breaks
// in dark mode. Both are high-signal: neither bans colour in general (theme
// editors, gradient/colour pickers, charts and code panes use literal colours
// everywhere) — they target the specific patterns that ignore the theme.
//
// Rule 1 — inlined token value in a <style> block.
//   The Appearance panel broke because it hand-rolled chrome with the *light*
//   value of a token (e.g. `color: #1a1813` instead of `var(--admin-fg)`), so
//   the dark-mode override had nothing to apply to. Flags a <style> block that
//   inlines the distinctive light value of a token whose value changes in dark
//   mode. Values are read live from admin-tokens.css. White/black,
//   mode-independent constants and `var(--token, #hex)` fallbacks are allowed.
//
// Rule 2 — raw indigo/blue/sky accent utility class.
//   The admin accent is `--admin-accent` (a navy in light, a light blue in
//   dark). Hardcoding e.g. `text-indigo-600` as an accent renders
//   dark-blue-on-dark in dark mode. Flags `*-{indigo,blue,sky}-NNN` utilities;
//   use the admin-accent tokens instead (`text-admin-accent`, ...).
//
// Rule 3 — raw gray utility class or solid bg-white in chrome.
//   The admin surfaces/text/borders are tokens that flip in dark mode. A raw
//   `text-gray-600`, `bg-gray-50`, `border-gray-200`, or solid `bg-white`
//   ignores the theme and renders light-on-light (or fixed gray) in dark mode.
//   Flags `*-gray-NNN` utilities and bare `bg-white`. Translucent white
//   (`bg-white/30`) is a legitimate overlay on dark elements and is NOT
//   flagged. Use the admin tokens (`text-admin-fg`/`-muted`, `bg-admin-surface`,
//   `border-admin-border`, …); for an always-dark element use `bg-admin-rail-bg`
//   + `bg-white/NN` dividers. Categorical/data grays (chart fills, status dots)
//   and literal previews/swatches use the escape hatches below.
//
// Escape hatches:
//   - per line:  a trailing  /* theme-token-allow: <reason> */  (also honoured
//     on the line directly above, for template attributes that can't carry an
//     inline comment).
//   - per file:  /* theme-palette-file: <reason> */  anywhere in a component
//     whose whole job is a named-colour palette or chart (Rule 2 only).
//
// Exported helpers are unit-tested in check-theme-tokens.test.mjs; the same
// test asserts the real src/ tree is clean, so this doubles as the CI gate.

import { existsSync } from 'node:fs'
import { readFile, readdir } from 'node:fs/promises'
import { fileURLToPath, pathToFileURL } from 'node:url'
import { dirname, join, relative } from 'node:path'

const here = dirname(fileURLToPath(import.meta.url))
export const WEB_ROOT = join(here, '..')
export const SRC_DIR = join(WEB_ROOT, 'src')
export const TOKENS_FILE = join(SRC_DIR, 'styles', 'admin-tokens.css')
// The vendored mood-web skin is styled only through --mood-* tokens; it must
// not carry literal colours that would ignore the admin theme.
export const SKIN_FILE = join(WEB_ROOT, 'node_modules', 'mood-web', 'presets', 'flat', 'skin.css')

const ALLOW_LINE = 'theme-token-allow'
const ALLOW_FILE = 'theme-palette-file'

// Rule 1: white/black are everywhere and legitimate; never flag them.
const GENERIC = new Set(['#fff', '#ffffff', '#000', '#000000'])
const HEX_RE = /#[0-9a-fA-F]{6}\b/g

// Rule 2: a utility class whose colour core is indigo/blue/sky at a numbered
// shade — `text-indigo-600`, `bg-blue-50`, `border-b-sky-500`, etc. The
// leading `-` anchors it to a utility prefix so prose never matches.
const ACCENT_UTIL_RE = /-(indigo|blue|sky)-(50|100|200|300|400|500|600|700|800|900)\b/g

// Rule 3: a gray utility at a numbered shade (`text-gray-600`, `bg-gray-50`,
// `border-gray-200`, `from-gray-100`, …) or a SOLID `bg-white`. The leading `-`
// anchors gray to a utility prefix so prose never matches. The `(?!\/)`
// lookahead lets translucent white (`bg-white/30`) through — that's a
// legitimate overlay on dark elements, not light-on-light chrome.
const GRAY_UTIL_RE = /-gray-(50|100|200|300|400|500|600|700|800|900)\b/g
const SOLID_WHITE_RE = /\bbg-white\b(?!\/)/g

// Rule 4: a raw neutral-gray hex, or a solid white background, inside a <style>
// block — the hex form of Rule 3 (gray utilities). The Appearance/portal chrome
// regressed in dark mode by hand-rolling <style> with Tailwind grays
// (`color: #6b7280`, `background: #fff`, `border: 1px solid #e5e7eb`) instead of
// the admin tokens. Rule 1 only catches the EXACT light value of a token, so raw
// Tailwind/near-pure grays slipped straight through. The Tailwind neutral ramps
// (slate/gray/zinc/neutral/stone, all shades) are an exact set; near-pure grays
// not on a ramp are caught by low channel spread. White/black stay legitimate
// as text/border (per Rule 1's GENERIC policy); only a SOLID white *background*
// is flagged, mirroring Rule 3's solid bg-white.
const TAILWIND_NEUTRALS = new Set([
  // slate
  '#f8fafc', '#f1f5f9', '#e2e8f0', '#cbd5e1', '#94a3b8', '#64748b', '#475569', '#334155', '#1e293b', '#0f172a', '#020617',
  // gray
  '#f9fafb', '#f3f4f6', '#e5e7eb', '#d1d5db', '#9ca3af', '#6b7280', '#4b5563', '#374151', '#1f2937', '#111827', '#030712',
  // zinc
  '#fafafa', '#f4f4f5', '#e4e4e7', '#d4d4d8', '#a1a1aa', '#71717a', '#52525b', '#3f3f46', '#27272a', '#18181b', '#09090b',
  // neutral
  '#f5f5f5', '#e5e5e5', '#d4d4d4', '#a3a3a3', '#737373', '#525252', '#404040', '#262626', '#171717', '#0a0a0a',
  // stone
  '#fafaf9', '#f5f5f4', '#e7e5e4', '#d6d3d1', '#a8a29e', '#78716c', '#57534e', '#44403c', '#292524', '#1c1917', '#0c0a09',
])
// Max per-channel spread for an off-ramp hex to still count as a "near-pure"
// gray (e.g. #1a1a1a, #222, #eee). Kept tight so faint *tints* — danger pinks
// (#fef2f2), accent lilacs (#faf5ff) — are NOT miscalled gray; those are a
// different concern (no neutral token fits them). The Tailwind cool-grays carry
// more blue tint than this, which is why they need the exact set above.
const NEUTRAL_SPREAD = 6
const ALL_HEX_RE = /#[0-9a-fA-F]{6}\b|#[0-9a-fA-F]{3}\b/g
// Solid white as a background only (text/border white stay fine). Non-global so
// .test() is stateless. Matches both the hex form (#fff / #ffffff) and the CSS
// keyword `white` — both are mode-ignoring light surfaces.
const STYLE_WHITE_BG_RE = /background(-color)?\s*:\s*(?:#(?:fff|ffffff)|white)\b/i

// Rule 5: raw admin-accent-ramp hexes inside a <style> block. These are the
// Indigo/Violet values that the admin UI historically used before the
// --admin-accent / --admin-accent-soft tokens existed. Using them literally
// hard-codes the OLD indigo accent and ignores any user-selected accent seed or
// future dark-mode accent flip. Map: hex (lowercase) -> suggested token name.
const ACCENT_HEX_TOKENS = new Map([
  ['#6366f1', '--admin-accent'],
  ['#eef2ff', '--admin-accent-soft'],
  ['#4338ca', '--admin-accent'],
  ['#a5b4fc', '--admin-accent'],
  ['#4f46e5', '--admin-accent'],
  ['#c7d2fe', '--admin-accent-soft'],
])

/** True if `hex` (lowercase 6-digit) is an admin-accent ramp value that has a
 *  CSS token equivalent. */
export function isAccentHex(hex) {
  return ACCENT_HEX_TOKENS.has(hex.toLowerCase())
}

/** True if `hex` is a neutral gray that should be an --admin-* token: an exact
 *  Tailwind neutral-ramp value, or an off-ramp near-pure gray (low channel
 *  spread). Pure white/black are excluded — they're handled by GENERIC policy
 *  (and, for solid white backgrounds, by STYLE_WHITE_BG_RE). */
export function isNeutralGrayHex(hex) {
  const h = hex.toLowerCase()
  if (GENERIC.has(h)) return false
  if (TAILWIND_NEUTRALS.has(h)) return true
  let s = h.slice(1)
  if (s.length === 3) s = s.split('').map((c) => c + c).join('')
  if (s.length !== 6) return false
  const r = parseInt(s.slice(0, 2), 16)
  const g = parseInt(s.slice(2, 4), 16)
  const b = parseInt(s.slice(4, 6), 16)
  return Math.max(r, g, b) - Math.min(r, g, b) <= NEUTRAL_SPREAD
}

/**
 * Build the map of forbidden literal -> [token names] from admin-tokens.css.
 * A literal is forbidden when it is the LIGHT value of a token whose value
 * actually changes in dark mode (so inlining it breaks the dark override),
 * excluding pure white/black.
 */
export function parseForbidden(cssText) {
  const declsOf = (re) => {
    const m = cssText.match(re)
    const out = {}
    if (!m) return out
    const decl = /(--admin-[\w-]+)\s*:\s*(#[0-9a-fA-F]{3,8})\s*;/g
    let d
    while ((d = decl.exec(m[1]))) out[d[1]] = d[2].toLowerCase()
    return out
  }
  const light = declsOf(/:root\s*\{([\s\S]*?)\}/)
  const dark = declsOf(/\[data-admin-theme="dark"\]\s*\{([\s\S]*?)\}/)

  const forbidden = new Map()
  for (const [name, lightHex] of Object.entries(light)) {
    const darkHex = dark[name]
    if (!darkHex || darkHex === lightHex) continue // mode-independent
    if (GENERIC.has(lightHex)) continue
    if (!forbidden.has(lightHex)) forbidden.set(lightHex, [])
    forbidden.get(lightHex).push(name)
  }
  return forbidden
}

/**
 * Rule 1. Scan one .vue file's <style> block(s) for inlined token values.
 * Returns an array of { kind:'inlined-token', file, line, hex, tokens, text }.
 */
export function scanFileText(text, forbidden, file = '<input>') {
  const out = []
  let inStyle = false
  text.split('\n').forEach((line, i) => {
    if (/<style[\s>]/.test(line)) inStyle = true
    if (inStyle && !line.includes(ALLOW_LINE)) {
      HEX_RE.lastIndex = 0
      let m
      while ((m = HEX_RE.exec(line))) {
        const hex = m[0].toLowerCase()
        if (!forbidden.has(hex)) continue
        // `var(--token, #hex)` is fine: the token wins in both modes and the
        // literal is only a defensive fallback if the var is ever undefined.
        if (new RegExp(`var\\(\\s*--[\\w-]+\\s*,\\s*${hex}`, 'i').test(line)) continue
        out.push({ kind: 'inlined-token', file, line: i + 1, hex, tokens: forbidden.get(hex), text: line.trim() })
      }
    }
    if (line.includes('</style>')) inStyle = false
  })
  return out
}

/**
 * Rule 2. Scan one .vue file for raw indigo/blue/sky accent utility classes.
 * Whole-file allowlist via the palette-file marker; per-line via the allow
 * marker on the line or the line directly above.
 * Returns an array of { kind:'accent-utility', file, line, matches, text }.
 */
export function scanAccentUtilities(text, file = '<input>') {
  if (text.includes(ALLOW_FILE)) return []
  const out = []
  const lines = text.split('\n')
  lines.forEach((line, i) => {
    const prev = i > 0 ? lines[i - 1] : ''
    if (line.includes(ALLOW_LINE) || prev.includes(ALLOW_LINE)) return
    const matches = [...line.matchAll(ACCENT_UTIL_RE)].map((m) => m[0].replace(/^-/, ''))
    if (matches.length) {
      out.push({ kind: 'accent-utility', file, line: i + 1, matches: [...new Set(matches)], text: line.trim() })
    }
  })
  return out
}

/**
 * Rule 3. Scan one .vue file for raw gray utility classes / solid bg-white.
 * Skips <style> blocks (this rule targets template utility classes; raw CSS
 * grays are out of scope). Whole-file allowlist via the palette-file marker;
 * per-line via the allow marker on the line or the line directly above.
 * Returns an array of { kind:'gray-utility', file, line, matches, text }.
 */
export function scanGrayUtilities(text, file = '<input>') {
  if (text.includes(ALLOW_FILE)) return []
  const out = []
  const lines = text.split('\n')
  let inStyle = false
  lines.forEach((line, i) => {
    if (/<style[\s>]/.test(line)) inStyle = true
    if (!inStyle) {
      const prev = i > 0 ? lines[i - 1] : ''
      if (!(line.includes(ALLOW_LINE) || prev.includes(ALLOW_LINE))) {
        const matches = [
          ...[...line.matchAll(GRAY_UTIL_RE)].map((m) => m[0].replace(/^-/, '')),
          ...[...line.matchAll(SOLID_WHITE_RE)].map((m) => m[0]),
        ]
        if (matches.length) {
          out.push({ kind: 'gray-utility', file, line: i + 1, matches: [...new Set(matches)], text: line.trim() })
        }
      }
    }
    if (line.includes('</style>')) inStyle = false
  })
  return out
}

/**
 * Rule 4. Scan one .vue file's <style> block(s) for raw neutral-gray hexes and
 * solid white backgrounds. Whole-file allowlist via the palette-file marker;
 * per-line via the allow marker on the line or the line directly above;
 * `var(--token, #hex)` fallbacks are allowed.
 * Returns an array of { kind:'gray-style-hex', file, line, matches, text }.
 */
export function scanStyleGrayHexes(text, file = '<input>') {
  if (text.includes(ALLOW_FILE)) return []
  const out = []
  const lines = text.split('\n')
  let inStyle = false
  lines.forEach((line, i) => {
    if (/<style[\s>]/.test(line)) inStyle = true
    if (inStyle) {
      const prev = i > 0 ? lines[i - 1] : ''
      if (!(line.includes(ALLOW_LINE) || prev.includes(ALLOW_LINE))) {
        const matches = []
        ALL_HEX_RE.lastIndex = 0
        let m
        while ((m = ALL_HEX_RE.exec(line))) {
          const hex = m[0].toLowerCase()
          if (!isNeutralGrayHex(hex)) continue
          // `var(--token, #hex)` is fine — the token wins, the literal is only a
          // defensive fallback. (This trusts any var, admin or public-theme: a
          // public component like AuthShell legitimately uses `var(--bg, #hex)`.)
          if (new RegExp(`var\\(\\s*--[\\w-]+\\s*,\\s*${hex}\\b`, 'i').test(line)) continue
          matches.push(hex)
        }
        if (STYLE_WHITE_BG_RE.test(line) && !/var\(\s*--[\w-]+\s*,\s*(?:#(?:fff|ffffff)|white)\b/i.test(line)) {
          matches.push('#fff (background)')
        }
        if (matches.length) {
          out.push({ kind: 'gray-style-hex', file, line: i + 1, matches: [...new Set(matches)], text: line.trim() })
        }
      }
    }
    if (line.includes('</style>')) inStyle = false
  })
  return out
}

/**
 * Rule 5. Scan one .vue file's <style> block(s) for raw admin-accent-ramp hexes
 * (indigo values that have --admin-accent / --admin-accent-soft equivalents).
 * Using them literally hard-codes the old indigo accent and ignores any
 * user-selected accent seed or future dark-mode accent flip.
 * Whole-file allowlist via the palette-file marker; per-line via the allow
 * marker on the line or the line directly above; `var(--token, #hex)` fallbacks
 * are allowed.
 * Returns an array of { kind:'accent-style-hex', file, line, matches, text }
 * where each entry in `matches` is a string like "#6366f1 -> var(--admin-accent)".
 */
export function scanStyleAccentHexes(text, file = '<input>') {
  if (text.includes(ALLOW_FILE)) return []
  const out = []
  const lines = text.split('\n')
  let inStyle = false
  lines.forEach((line, i) => {
    if (/<style[\s>]/.test(line)) inStyle = true
    if (inStyle) {
      const prev = i > 0 ? lines[i - 1] : ''
      if (!(line.includes(ALLOW_LINE) || prev.includes(ALLOW_LINE))) {
        const matches = []
        ALL_HEX_RE.lastIndex = 0
        let m
        while ((m = ALL_HEX_RE.exec(line))) {
          const hex = m[0].toLowerCase()
          if (!ACCENT_HEX_TOKENS.has(hex)) continue
          const token = ACCENT_HEX_TOKENS.get(hex)
          // `var(--token, #hex)` is fine — the token wins, the literal is only a
          // defensive fallback.
          if (new RegExp(`var\\(\\s*--[\\w-]+\\s*,\\s*${hex}\\b`, 'i').test(line)) continue
          matches.push(`${hex} -> var(${token})`)
        }
        if (matches.length) {
          out.push({ kind: 'accent-style-hex', file, line: i + 1, matches: [...new Set(matches)], text: line.trim() })
        }
      }
    }
    if (line.includes('</style>')) inStyle = false
  })
  return out
}

/**
 * Scan a plain stylesheet with the <style>-block rules (1, 4 and 5) by
 * wrapping it as a one-block component; line numbers are corrected for the
 * added opening line.
 */
export function scanSkinFile(cssText, forbidden, file = '<input>') {
  const wrapped = `<style>
${cssText}
</style>`
  return [
    ...scanFileText(wrapped, forbidden, file),
    ...scanStyleGrayHexes(wrapped, file),
    ...scanStyleAccentHexes(wrapped, file),
  ].map((v) => ({ ...v, line: v.line - 1 }))
}

async function vueFiles(dir) {
  const entries = await readdir(dir, { withFileTypes: true, recursive: true })
  return entries
    .filter((d) => !d.isDirectory() && d.name.endsWith('.vue'))
    .map((d) => join(d.parentPath, d.name))
}

// Files read at once, so the per-file waits on a mounted drive overlap.
const READ_BATCH_SIZE = 64

/** Read files READ_BATCH_SIZE at a time. */
async function readAll(files) {
  const texts = []
  for (let i = 0; i < files.length; i += READ_BATCH_SIZE) {
    texts.push(...(await Promise.all(files.slice(i, i + READ_BATCH_SIZE).map((f) => readFile(f, 'utf8')))))
  }
  return texts
}

/** Walk srcDir, run both rules on every .vue file, and return all violations. */
export async function collectViolations({ srcDir = SRC_DIR, tokensFile = TOKENS_FILE, skinFile = SKIN_FILE } = {}) {
  const forbidden = parseForbidden(await readFile(tokensFile, 'utf8'))
  const violations = []
  const files = await vueFiles(srcDir)
  const texts = await readAll(files)
  files.forEach((f, i) => {
    const rel = relative(WEB_ROOT, f).replace(/\\/g, '/')
    const text = texts[i]
    violations.push(...scanFileText(text, forbidden, rel))
    violations.push(...scanAccentUtilities(text, rel))
    violations.push(...scanGrayUtilities(text, rel))
    violations.push(...scanStyleGrayHexes(text, rel))
    violations.push(...scanStyleAccentHexes(text, rel))
  })
  if (existsSync(skinFile)) {
    const rel = relative(WEB_ROOT, skinFile).replace(/\\/g, '/')
    violations.push(...scanSkinFile(await readFile(skinFile, 'utf8'), forbidden, rel))
  }
  return { forbidden, violations }
}

async function main() {
  const { forbidden, violations } = await collectViolations()

  if (forbidden.size === 0) {
    console.error(
      'check-theme-tokens: found no mode-varying token values to watch — ' +
        'admin-tokens.css may have changed shape. Aborting so this never ' +
        'silently passes.',
    )
    process.exit(2)
  }

  const inlined = violations.filter((v) => v.kind === 'inlined-token')
  const utils = violations.filter((v) => v.kind === 'accent-utility')
  const grays = violations.filter((v) => v.kind === 'gray-utility')
  const styleGrays = violations.filter((v) => v.kind === 'gray-style-hex')
  const accentHexes = violations.filter((v) => v.kind === 'accent-style-hex')

  if (inlined.length) {
    console.error(
      `\n✖ ${inlined.length} hardcoded admin-token value(s) in component <style> blocks.\n`,
    )
    console.error('  These inline the LIGHT value of a theme token, so they ignore dark mode.')
    console.error('  Use the CSS variable instead (it follows light/dark):\n')
    for (const v of inlined) {
      const suggest = v.tokens.map((t) => `var(${t})`).join(' or ')
      console.error(`  ${v.file}:${v.line}`)
      console.error(`    ${v.hex}  ->  ${suggest}`)
      console.error(`    | ${v.text}`)
    }
    console.error('\n  Intentional, mode-independent literal? Add a trailing')
    console.error(`  /* ${ALLOW_LINE}: <reason> */  comment on that line.\n`)
  }

  if (utils.length) {
    console.error(`\n✖ ${utils.length} hardcoded indigo/blue/sky accent utility class(es).\n`)
    console.error('  The admin accent is mode-aware; raw indigo/blue renders dark-on-dark in')
    console.error('  dark mode. Use the admin-accent tokens (text-admin-accent, bg-admin-accent,')
    console.error('  bg-admin-accent-soft, border-admin-accent, ...):\n')
    for (const v of utils) {
      console.error(`  ${v.file}:${v.line}`)
      console.error(`    ${v.matches.join(', ')}`)
      console.error(`    | ${v.text}`)
    }
    console.error('\n  Categorical/data colour (badge, chart, type map)? Mark the line with a')
    console.error(`  /* ${ALLOW_LINE}: <reason> */ comment (or the line above), or — for a`)
    console.error(`  component that is wholly a colour palette — add /* ${ALLOW_FILE}: <reason> */.\n`)
  }

  if (grays.length) {
    console.error(`\n✖ ${grays.length} raw gray utility / solid bg-white class(es).\n`)
    console.error('  These ignore the admin theme and render light-on-light (or fixed gray) in')
    console.error('  dark mode. Use the admin tokens (text-admin-fg / text-admin-muted,')
    console.error('  bg-admin-surface, border-admin-border, ...); for an always-dark element use')
    console.error('  bg-admin-rail-bg with bg-white/NN dividers:\n')
    for (const v of grays) {
      console.error(`  ${v.file}:${v.line}`)
      console.error(`    ${v.matches.join(', ')}`)
      console.error(`    | ${v.text}`)
    }
    console.error('\n  Literal preview / swatch / data-visual (chart fill, status dot, font sample)?')
    console.error(`  Mark the line with a /* ${ALLOW_LINE}: <reason> */ comment (or the line`)
    console.error(`  above), or — for a whole preview/palette component — add /* ${ALLOW_FILE}: <reason> */.\n`)
  }

  if (styleGrays.length) {
    console.error(`\n✖ ${styleGrays.length} raw neutral-gray hex / solid white background in <style> block(s).\n`)
    console.error('  These hand-roll chrome with a literal gray (or white surface) instead of the')
    console.error('  admin tokens, so they ignore the theme and render fixed-gray (or light-on-light)')
    console.error('  in dark mode. Use the admin tokens (color: var(--admin-fg) / var(--admin-muted),')
    console.error('  background: var(--admin-surface) / var(--admin-bg), border-color: var(--admin-border)):\n')
    for (const v of styleGrays) {
      console.error(`  ${v.file}:${v.line}`)
      console.error(`    ${v.matches.join(', ')}`)
      console.error(`    | ${v.text}`)
    }
    console.error('\n  Genuine literal (always-dark surface, gradient stop, SVG/chart fill, colour swatch)?')
    console.error(`  Mark the line with a /* ${ALLOW_LINE}: <reason> */ comment (or the line above),`)
    console.error(`  or — for a whole preview/palette component — add /* ${ALLOW_FILE}: <reason> */.\n`)
  }

  if (accentHexes.length) {
    console.error(`\n✖ ${accentHexes.length} raw admin-accent-ramp hex(es) in <style> block(s).\n`)
    console.error('  These hard-code the old indigo accent and ignore --admin-accent / --admin-accent-soft.')
    console.error('  Replace with the CSS variable (it follows any user-selected accent seed):\n')
    for (const v of accentHexes) {
      console.error(`  ${v.file}:${v.line}`)
      console.error(`    ${v.matches.join(', ')}`)
      console.error(`    | ${v.text}`)
    }
    console.error('\n  Intentional decorative literal (gradient stop, preview thumbnail)?')
    console.error(`  Mark the line with a /* ${ALLOW_LINE}: <reason> */ comment (or the line above),`)
    console.error(`  or — for a whole palette/preview component — add /* ${ALLOW_FILE}: <reason> */.\n`)
  }

  if (violations.length) process.exit(1)

  console.log(
    `check-theme-tokens: ok — no inlined token values or raw accent utilities ` +
      `(watching ${forbidden.size} light value${forbidden.size === 1 ? '' : 's'}).`,
  )
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) await main()
