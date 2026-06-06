#!/usr/bin/env node
// web/scripts/check-theme-tokens.mjs
//
// Guards against the failure mode that silently broke the Appearance panel
// in dark mode: a component <style> block that hand-rolls chrome with the
// *light* value of an admin theme token (e.g. `color: #1a1813` instead of
// `color: var(--admin-fg)`). Inlining the literal means the dark-mode token
// override has nothing to apply to, so the surface stays light on a dark app.
//
// High-signal by design. It does NOT ban hex in general — theme-editor
// previews, gradient/colour pickers, fixture previews and always-dark code
// panes all use literal colours legitimately (~600 across the tree). It only
// flags the handful of *distinctive* light token values, read live from
// admin-tokens.css so the list stays correct as tokens change. White/black
// and mode-independent constants (status colours, the always-dark rail) are
// never flagged, and `var(--token, #hex)` fallbacks are allowed.
//
// Escape hatch: a genuinely intentional, mode-independent literal can carry a
// trailing `/* theme-token-allow: <reason> */` comment on the same line.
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

// White/black are everywhere and legitimate; never flag them.
const GENERIC = new Set(['#fff', '#ffffff', '#000', '#000000'])
const HEX_RE = /#[0-9a-fA-F]{6}\b/g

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
 * Scan one .vue file's text for forbidden literals inside <style> blocks.
 * Returns an array of { file, line, hex, tokens, text }.
 */
export function scanFileText(text, forbidden, file = '<input>') {
  const out = []
  let inStyle = false
  text.split('\n').forEach((line, i) => {
    if (/<style[\s>]/.test(line)) inStyle = true
    if (inStyle && !line.includes('theme-token-allow')) {
      HEX_RE.lastIndex = 0
      let m
      while ((m = HEX_RE.exec(line))) {
        const hex = m[0].toLowerCase()
        if (!forbidden.has(hex)) continue
        // `var(--token, #hex)` is fine: the token wins in both modes and the
        // literal is only a defensive fallback if the var is ever undefined.
        if (new RegExp(`var\\(\\s*--[\\w-]+\\s*,\\s*${hex}`, 'i').test(line)) continue
        out.push({ file, line: i + 1, hex, tokens: forbidden.get(hex), text: line.trim() })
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

/** Walk srcDir, scan every .vue file, and return all violations. */
export function collectViolations({ srcDir = SRC_DIR, tokensFile = TOKENS_FILE } = {}) {
  const forbidden = parseForbidden(readFileSync(tokensFile, 'utf8'))
  const violations = []
  for (const f of vueFiles(srcDir)) {
    const rel = relative(WEB_ROOT, f).replace(/\\/g, '/')
    violations.push(...scanFileText(readFileSync(f, 'utf8'), forbidden, rel))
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

  if (violations.length) {
    console.error(
      `\n✖ ${violations.length} hardcoded admin-token value(s) in component <style> blocks.\n`,
    )
    console.error('  These inline the LIGHT value of a theme token, so they ignore dark mode.')
    console.error('  Use the CSS variable instead (it follows light/dark):\n')
    for (const v of violations) {
      const suggest = v.tokens.map((t) => `var(${t})`).join(' or ')
      console.error(`  ${v.file}:${v.line}`)
      console.error(`    ${v.hex}  ->  ${suggest}`)
      console.error(`    | ${v.text}`)
    }
    console.error('\n  If a literal is genuinely intentional and mode-independent, add a')
    console.error('  trailing  /* theme-token-allow: <reason> */  comment on that line.\n')
    process.exit(1)
  }

  console.log(
    `check-theme-tokens: ok — no inlined token values found ` +
      `(watching ${forbidden.size} light value${forbidden.size === 1 ? '' : 's'}).`,
  )
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) main()
