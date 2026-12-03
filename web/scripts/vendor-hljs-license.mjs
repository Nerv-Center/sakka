// Write highlight.js's licence beside the bundle that `vendor:hljs` builds.
//
// The bundle is minified without comments, and BSD-3-Clause asks that a
// redistribution in binary form carries the notice. The theme's static folder
// ships both files in the binary and in every published site.
//
// Usage: node scripts/vendor-hljs-license.mjs <highlight.js package directory> <output file>
import { readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'

/** The package's name and version, then its LICENSE text. */
export function licenceText(packageDir) {
  const { version } = JSON.parse(readFileSync(join(packageDir, 'package.json'), 'utf8'))
  const licence = readFileSync(join(packageDir, 'LICENSE'), 'utf8').replace(/\r\n?/g, '\n').trim()
  return `highlight.js ${version}\n\n${licence}\n`
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const [packageDir, output] = process.argv.slice(2)
  writeFileSync(output, licenceText(packageDir))
}
