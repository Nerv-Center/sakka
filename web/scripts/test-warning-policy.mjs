// Exercise the real build/test tools, including their process exit codes.
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { existsSync, mkdtempSync, writeFileSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'

const web = fileURLToPath(new URL('..', import.meta.url))
const directory = mkdtempSync(join(tmpdir(), 'sakka-warning-policy-'))
const setup = resolve(web, 'test/strict-warnings.ts')
const strict = resolve(web, 'build/strict-warnings.ts')
const vite = pathToFileURL(resolve(web, 'node_modules/vite/dist/node/index.js')).href
const vitest = pathToFileURL(resolve(web, 'node_modules/vitest/dist/index.js')).href
let failures = 0

function run(label, args, shouldPass) {
  const result = spawnSync(process.execPath, args, { cwd: web, encoding: 'utf8', timeout: 60_000 })
  const success = !result.error && result.status === 0
  if (success !== shouldPass || result.error || result.signal) {
    failures++
    console.error(`${label}: expected ${shouldPass ? 'success' : 'failure'}, got ${result.status}`)
    console.error(result.stdout + result.stderr)
  } else {
    console.log(`${label}: verified exit ${result.status}`)
  }
}

try {
  writeFileSync(join(directory, 'entry.js'), 'console.log(1)\n')
  // A real Vite build triggers each warning route; a clean build must still work.
  for (const method of ['clean', 'warn', 'warnOnce']) {
    const config = join(directory, `vite-${method}.mjs`)
    writeFileSync(config, `import { build, createLogger } from ${JSON.stringify(vite)};
      ${existsSync(strict) ? `import { strictBuildLogger } from ${JSON.stringify(pathToFileURL(strict).href)};` : ''}
      const logger = ${existsSync(strict) ? 'strictBuildLogger()' : 'createLogger()'};
      await build({configFile:false, root:${JSON.stringify(directory)}, customLogger:logger,
        plugins:[{name:'warning-probe', buildStart(){${method === 'clean' ? '' : `logger.${method}('deliberate build warning')`}}}],
        build:{write:false, minify:false, rollupOptions:{input:${JSON.stringify(join(directory, 'entry.js'))}}}});`)
    run(`vite ${method}`, [config], method === 'clean')
  }
  const config = join(directory, 'vitest.config.mjs')
  writeFileSync(config, `export default {root:${JSON.stringify(directory)}, test:{
    environment:'node', maxWorkers:1, include:['probe.test.mjs'],
    setupFiles:${JSON.stringify(existsSync(setup) ? [setup] : [])}}}`)
  const probes = [
    ['clean', 'expect(1).toBe(1)', true],
    ['expected warning', "const warning = vi.spyOn(console, 'warn').mockImplementation(() => {}); try { console.warn('expected'); expect(warning.mock.calls).toEqual([['expected']]) } finally { warning.mockRestore() }", true],
    ['unexpected warning', "console.warn('deliberate unit warning')", false],
    ['Node warning', "process.emitWarning('deliberate Node warning'); await new Promise(resolve => setImmediate(resolve))", false],
  ]
  for (const [label, body, pass] of probes) {
    writeFileSync(join(directory, 'probe.test.mjs'), `import {test,expect,vi} from ${JSON.stringify(vitest)}; test('probe',async()=>{${body}})`)
    run(`vitest ${label}`, [resolve(web, 'node_modules/vitest/vitest.mjs'), 'run', '--config', config], pass)
  }
} finally {
  rmSync(directory, { recursive: true, force: true })
}
assert.equal(failures, 0, `${failures} warning-policy regressions`)
