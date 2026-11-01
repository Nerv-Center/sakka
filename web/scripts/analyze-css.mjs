#!/usr/bin/env node
// CSS health metrics for the project's own theme CSS, via Project Wallace's
// css-analyzer. Report-only — it complements stylelint (`lint:css`, which
// enforces rules) and the Rust addon scanner (which sandboxes *untrusted* CSS).
// This just surfaces specificity / complexity / size numbers so regressions in
// the project's *trusted* CSS are visible. Run via `pnpm analyze:css`.

import { readdirSync, readFileSync } from 'node:fs'
import { pathToFileURL } from 'node:url'
import { analyze } from '@projectwallace/css-analyzer'
import { calculate } from '@projectwallace/css-code-quality'

// Paths are resolved relative to this script (web/scripts/), so it works from
// any cwd. The theme CSS lives at repo-root/engine/scaffold/...
// style.css imports its topic files from style/, so each is reported too.
const themeStatic = '../../engine/scaffold/themes/vanilla-base/static/'
const styleParts = readdirSync(new URL(`${themeStatic}style/`, import.meta.url))
  .filter(name => name.endsWith('.css'))
  .sort()
  .map(name => `${themeStatic}style/${name}`)
const files = [
  `${themeStatic}style.css`,
  ...styleParts,
  `${themeStatic}page-controls.css`,
]

const criteria = {
  Imports: '10 points per source @import; imported assets are not resolved',
  EmptyRules: '1 point per empty rule',
  DeclarationDuplications: 'uniqueness < 0.66; floor(repeated ratio * 10); repeated declaration text across the stylesheet, not a within-rule duplicate diagnostic',
  SelectorDuplications: 'uniqueness < 0.66; floor(repeated ratio * 10)',
  CssSize: '5 points above 200000 source characters',
  TooMuchComments: 'min(10, floor(comment characters / 250)); includes useful source documentation and markers',
  TooMuchEmbeddedContent: 'min(20, floor(embedded source size / 250))',
  SourceLinesOfCode: 'min(15, floor((lines - 10000) / 1000)) above 10000 lines',
  AverageSelectorsPerRule: 'min(15, floor((mean - 2) * 5)) above 2',
  AverageDeclarationsPerRule: 'min(15, floor((mean - 5) * 5)) above 5',
  MaxSelectorsPerRule: 'min(15, ceil((max - 10) / 2)) above 10',
  MaxDeclarationsPerRule: 'min(15, ceil((max - 10) / 2)) above 10; includes global and component token definitions',
  MoreThanMostCommonSelectorsPerRule: 'above-mode count > 10% of rules; min(15, floor(count / 100))',
  // This reflects the installed library, which compares declarations to the
  // selector-count mode rather than the declaration-count mode.
  MoreThanMostCommonDeclarationsPerRule: 'count above selector-count mode > 10% of rules; min(15, floor(count / 100)); value is declaration-count mode',
  MoreThanMostCommonSelectorComplexity: 'above-mode count > 10% of selectors; min(10, floor(count / 100))',
  MoreThanMostCommonSelectorSpecificity: 'above-mode count > 10% of selectors; min(10, floor(count / 100))',
  MaxSelectorComplexity: 'min(5, ceil((max - 5) / 2)) above 5; structural state selectors are counted',
  AverageSelectorComplexity: 'min(10, ceil((mean - 2) * 2)) above 2; structural state selectors are counted',
  IdSelectorRatio: 'min(5, floor((ratio - 0.01) * 10)) above 0.01',
  ImportantRatio: 'min(5, floor((ratio - 0.01) * 10)) above 0.01',
}

export function reportCss(css) {
  const r = analyze(css, { useLocations: true })
  const q = calculate(css)
  const spec = r?.selectors?.specificity?.max
  const lines = [
    `  source size      ${r.stylesheet.size} characters; ${Buffer.byteLength(css)} UTF-8 bytes`,
    `  rules            ${r.rules.total}`,
    `  selectors        ${r.selectors.total}`,
    `  declarations     ${r.declarations.total}`,
    `  !important       ${r.declarations.importants.total}`,
    `  max specificity  ${Array.isArray(spec) ? spec.join(',') : JSON.stringify(spec)}`,
    `  max complexity   ${r.selectors.complexity.max}`,
    `  heuristic scores performance=${q.performance.score}; maintainability=${q.maintainability.score}; complexity=${q.complexity.score}`,
  ]
  for (const violation of q.violations) {
    lines.push(`  ${violation.id}: value=${JSON.stringify(violation.value)}; penalty=${violation.score}`)
    lines.push(`    ${criteria[violation.id] ?? 'Unclassified library observation; inspect the installed css-code-quality guard.'}`)
  }
  for (const [label, metric] of [['max declarations', r.rules.declarations], ['max complexity', r.selectors.complexity]]) {
    const locations = metric.uniqueWithLocations[metric.max] ?? []
    lines.push(`  ${label} source lines: ${[...new Set(locations.map(location => location.line))].join(', ')}`)
  }
  return lines.join('\n')
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  console.log('Source-only CSS observations (Project Wallace); not browser performance measurements.')
  console.log('Includes comments, global tokens/resets and component rules; imports are not resolved. Stylelint remains the enforced CSS check.')
  let readError = false
  for (const rel of files) {
    let css
    try {
      css = readFileSync(new URL(rel, import.meta.url), 'utf8')
    } catch (e) {
      console.error(`! cannot read ${rel}: ${e.message}`)
      readError = true
      continue
    }
    console.log(`\n${rel.replace('../../', '')}\n${reportCss(css)}`)
  }
  // Only missing source assets fail this informational report.
  process.exitCode = readError ? 1 : 0
}
