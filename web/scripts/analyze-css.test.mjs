// @vitest-environment node
import { execFileSync } from 'node:child_process'
import { readdirSync, readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { analyze } from '@projectwallace/css-analyzer'
import { calculate } from '@projectwallace/css-code-quality'
import { expect, it } from 'vitest'
import { reportCss } from './analyze-css.mjs'

const theme = new URL('../../engine/scaffold/themes/vanilla-base/static/', import.meta.url)
// style.css imports the topic files in style/; each is a source file of its own.
const styleParts = readdirSync(new URL('style/', theme)).filter(name => name.endsWith('.css')).map(name => `style/${name}`)
const stylesheets = ['style.css', ...styleParts, 'page-controls.css']

it('reports every real source observation and exact value without treating it as measured performance', () => {
  const output = execFileSync(process.execPath, [fileURLToPath(new URL('./analyze-css.mjs', import.meta.url))], { encoding: 'utf8' })
  expect(output).toContain('Source-only CSS observations')
  expect(output).toContain('not browser performance measurements')
  expect(styleParts).toContain('style/hero.css')
  for (const name of stylesheets) {
    expect(output).toContain(`engine/scaffold/themes/vanilla-base/static/${name}
`)
    const css = readFileSync(new URL(name, theme), 'utf8')
    const quality = calculate(css)
    expect(output).toContain(`performance=${quality.performance.score}; maintainability=${quality.maintainability.score}; complexity=${quality.complexity.score}`)
    for (const violation of quality.violations) {
      expect(output).toContain(`${violation.id}: value=${JSON.stringify(violation.value)}; penalty=${violation.score}`)
    }
  }
}, process.env.CI_PIPELINE_EVENT ? 15_000 : undefined)

it('distinguishes valid declaration reuse across selectors from within-rule duplication', () => {
  const css = '.first { color: red; }\n.second { color: red; }'
  const analysis = analyze(css)
  expect(analysis.rules.declarations.max).toBe(1)
  expect(analysis.declarations.uniquenessRatio).toBe(0.5)
  const output = reportCss(css)
  expect(output).toContain('DeclarationDuplications: value=0.5; penalty=5')
  expect(output).toContain('repeated declaration text across the stylesheet, not a within-rule duplicate diagnostic')
  expect(output).toContain('uniqueness < 0.66')
})

it('retains comments, token definitions and structural selectors in source metrics with locations', () => {
  const css = `/* ${'useful documentation '.repeat(20)} */\n:root {\n${Array.from({ length: 12 }, (_, i) => `--token-${i}: ${i};`).join('\n')}\n}\nbody.active:has(> .toolbar:not([hidden])) { padding-top: 28px; }`
  const analysis = analyze(css)
  const output = reportCss(css)
  expect(analysis.rules.declarations.max).toBe(12)
  expect(output).toContain(`TooMuchComments: value=${analysis.stylesheet.comments.size}`)
  expect(output).toContain('includes useful source documentation and markers')
  expect(output).toContain('MaxDeclarationsPerRule: value=12; penalty=1')
  expect(output).toContain('includes global and component token definitions')
  expect(output).toContain('max declarations source lines: 2')
  expect(output).toContain(`MaxSelectorComplexity: value=${analysis.selectors.complexity.max}`)
  expect(output).toContain('structural state selectors are counted')
  expect(output).toContain('max complexity source lines: 16')
})

it('contains no empty theme rules while preserving meaningful comments and toolbar visibility selectors', () => {
  for (const name of ['style.css', ...styleParts]) {
    expect(analyze(readFileSync(new URL(name, theme), 'utf8')).rules.empty.total).toBe(0)
  }
  expect(readFileSync(new URL('style/hero.css', theme), 'utf8')).toContain('/* >>> sakka-hero:carousel */')
  const controls = readFileSync(new URL('page-controls.css', theme), 'utf8')
  expect(controls).toContain('body.sakka-bar-strip-active:has(> .sakka-bar--strip:not([hidden]))')
})
