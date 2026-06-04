#!/usr/bin/env node
// CSS health metrics for the project's own theme CSS, via Project Wallace's
// css-analyzer. Report-only — it complements stylelint (`lint:css`, which
// enforces rules) and the Rust addon scanner (which sandboxes *untrusted* CSS).
// This just surfaces specificity / complexity / size numbers so regressions in
// the project's *trusted* CSS are visible. Run via `pnpm analyze:css`.

import { readFileSync } from 'node:fs'
import { analyze } from '@projectwallace/css-analyzer'
import { calculate } from '@projectwallace/css-code-quality'

// Paths are resolved relative to this script (web/scripts/), so it works from
// any cwd. The theme CSS lives at repo-root/engine/scaffold/...
const files = [
  '../../engine/scaffold/themes/vanilla-base/static/style.css',
  '../../engine/scaffold/themes/vanilla-base/static/page-controls.css',
]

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

  const r = analyze(css)
  const spec = r?.selectors?.specificity?.max
  console.log(`\n${rel.replace('../../', '')}`)
  console.log(`  size             ${(r?.stylesheet?.size ?? css.length).toLocaleString()} bytes`)
  console.log(`  rules            ${r?.rules?.total ?? 'n/a'}`)
  console.log(`  selectors        ${r?.selectors?.total ?? 'n/a'}`)
  console.log(`  declarations     ${r?.declarations?.total ?? 'n/a'}`)
  console.log(`  !important        ${r?.declarations?.importants?.total ?? 'n/a'}`)
  console.log(`  max specificity  ${Array.isArray(spec) ? spec.join(',') : JSON.stringify(spec ?? 'n/a')}`)
  console.log(`  max complexity   ${r?.selectors?.complexity?.max ?? 'n/a'}`)

  // Code-quality score (Project Wallace) — performance / maintainability /
  // complexity, plus any guards the CSS trips.
  const q = calculate(css)
  console.log(
    `  quality          perf ${q.performance.score}  ·  maint ${q.maintainability.score}` +
    `  ·  cplx ${q.complexity.score}`,
  )
  if (q.violations.length > 0) {
    const ids = [...new Set(q.violations.map((v) => v.id))].join(', ')
    console.log(`  guards tripped   ${ids}`)
  }
}

// Fail only when a file is missing (a moved/renamed asset CI should catch);
// the metrics themselves are informational and never fail the build.
process.exit(readError ? 1 : 0)
