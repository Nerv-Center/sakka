// @vitest-environment node
import { describe, expect, it } from 'vitest'
import { resolve } from 'node:path'
import { build } from 'vite'

const modulePath = (path: string) => resolve(path).replaceAll('\\', '/')

describe('api client bundle', () => {
  // Every admin page loads the api client in the app's entry chunk, so a
  // contract it validates counts against the entry's size limit. The
  // settings export contract embeds the whole home Portal document and is
  // only needed by the General settings page.
  it('does not carry the settings export contract', async () => {
    const result = await build({
      configFile: false,
      logLevel: 'silent',
      resolve: { alias: { '@': resolve('src') } },
      build: {
        write: false,
        minify: false,
        lib: { entry: resolve('src/api/client.ts'), formats: ['es'] },
        // Bundle only the client and the generated contracts. The router (the
        // whole app, loaded after a sign-out), app modules and packages are
        // not part of this measurement; the contracts are pure annotated, so
        // an unused one still drops with TypeBox left external.
        rollupOptions: { external: id => id === '../router' || id.startsWith('@/') || /^[a-z@]/.test(id) },
      },
    })
    const output = (Array.isArray(result) ? result[0]! : result).output
    const chunk = output.find(item => item.type === 'chunk')
    if (chunk?.type !== 'chunk') throw new Error('Missing client bundle')
    expect(chunk.modules[modulePath('src/api/client.ts')]).toBeDefined()
    const settingsExport = chunk.modules[modulePath('src/api/generated/settings_export.tb.ts')]
    // A small registry initializer may remain, as in contract-bundles.test.ts;
    // constructing the export contract must not.
    expect(settingsExport?.renderedLength ?? 0).toBeLessThan(1_000)
  }, 60_000)
})
