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

import { readFileSync, readdirSync } from 'node:fs'
import { fileURLToPath, pathToFileURL } from 'node:url'
import { dirname, join, relative } from 'node:path'

const here = dirname(fileURLToPath(import.meta.url))
export const WEB_ROOT = join(here, '..')
export const SRC_DIR = join(WEB_ROOT, 'src')
export const TOKENS_FILE = join(SRC_DIR, 'styles', 'admin-tokens.css')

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

function vueFiles(dir) {
  const out = []
  for (const ent of readdirSync(dir, { withFileTypes: true })) {
    const p = join(dir, ent.name)
    if (ent.isDirectory()) out.push(...vueFiles(p))
    else if (ent.name.endsWith('.vue')) out.push(p)
  }
  return out
}

/** Walk srcDir, run both rules on every .vue file, and return all violations. */
export function collectViolations({ srcDir = SRC_DIR, tokensFile = TOKENS_FILE } = {}) {
  const forbidden = parseForbidden(readFileSync(tokensFile, 'utf8'))
  const violations = []
  for (const f of vueFiles(srcDir)) {
    const rel = relative(WEB_ROOT, f).replace(/\\/g, '/')
    const text = readFileSync(f, 'utf8')
    violations.push(...scanFileText(text, forbidden, rel))
    violations.push(...scanAccentUtilities(text, rel))
    violations.push(...scanGrayUtilities(text, rel))
  }
  return { forbidden, violations }
}

function main() {
  const { forbidden, violations } = collectViolations()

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

  if (violations.length) process.exit(1)

  console.log(
    `check-theme-tokens: ok — no inlined token values or raw accent utilities ` +
      `(watching ${forbidden.size} light value${forbidden.size === 1 ? '' : 's'}).`,
  )
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) main()
