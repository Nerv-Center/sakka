// @vitest-environment node
import { describe, expect, it } from 'vitest'
import { resolve } from 'node:path'
import { runInNewContext } from 'node:vm'
import { build } from 'vite'

describe('generated contract bundles', () => {
  it('loads only the requested schemas while retaining validation and cleaning', async () => {
    const result = await build({
      configFile: false,
      logLevel: 'silent',
      plugins: [{
        name: 'contract-fixture',
        resolveId(id) { if (id === 'contract-fixture' || id.replaceAll('\\', '/') === resolve('contract-fixture').replaceAll('\\', '/')) return '\0contract-fixture' },
        load(id) {
          if (id !== '\0contract-fixture') return
          return `
            import { UserInfo, Destination } from ${JSON.stringify(resolve('src/api/generated/index.ts'))};
            import { Value } from ${JSON.stringify(resolve('node_modules/@sinclair/typebox/build/esm/value/index.mjs'))};
            export function check(value) { return Value.Check(UserInfo, value) }
            export function clean(value) { return Value.Clean(UserInfo, value) }
            export function checkDestination(value) { return Value.Check(Destination, value) }
            export function checkOverlappingDestination(value) {
              return Value.Check({ ...Destination, oneOf: [Destination.oneOf[0], Destination.oneOf[0]] }, value)
            }
          `
        },
      }],
      build: { write: false, minify: false, lib: { entry: 'contract-fixture', formats: ['cjs'] } },
    })
    const output = (Array.isArray(result) ? result[0]! : result).output
    const chunk = output.find(item => item.type === 'chunk')!
    expect(chunk.type).toBe('chunk')
    if (chunk.type !== 'chunk') throw new Error('Missing contract bundle')
    // The unrelated 80KB theme schema used to execute merely because this
    // consumer imports the generated barrel for its login response.
    const unusedTheme = chunk.modules[resolve('src/api/generated/theme_manifest.tb.ts').replaceAll('\\', '/')]
    // A small registry initializer may remain; constructing the unused theme
    // contract must not. Check emitted size, since Rollup drops variable names
    // while retaining constructor calls whose side effects are unknown.
    expect(unusedTheme?.renderedLength ?? 0).toBeLessThan(1_000)
    const exports: {
      check?: (value: unknown) => boolean
      clean?: (value: unknown) => unknown
      checkDestination?: (value: unknown) => boolean
      checkOverlappingDestination?: (value: unknown) => boolean
    } = {}
    runInNewContext(chunk.code, { exports })
    const user = { id: 1, username: 'reader', role: 'viewer' }
    expect(exports.check!(user)).toBe(true)
    expect(exports.check!({ ...user, id: 'one' })).toBe(false)
    expect(exports.clean!({ ...user, unexpected: 'drop me' })).toEqual(user)
    // Destination uses ExtendedOneOf at the root and for its nested scope.
    // Execute the emitted bundle so registry removal cannot hide behind a
    // source-only test of the generated schema.
    const portal = { kind: 'portal', scope: { kind: 'this_space' } }
    expect(exports.checkDestination!(portal)).toBe(true)
    expect(exports.checkDestination!({ kind: 'page', key: 'page-one', scope: { kind: 'space', key: 'space-one' } })).toBe(true)
    expect(exports.checkDestination!({ kind: 'url', url: '/read' })).toBe(true)
    expect(exports.checkDestination!({ ...portal, kind: 'unknown' })).toBe(false)
    expect(exports.checkDestination!({ ...portal, scope: { kind: 'space' } })).toBe(false)
    expect(exports.checkDestination!({ kind: 'url', url: 42 })).toBe(false)
    expect(exports.checkDestination!({ ...portal, unexpected: 'reject me' })).toBe(false)
    // A value matching two branches must fail: replacing oneOf with an
    // ordinary union would silently weaken validation.
    expect(exports.checkOverlappingDestination!(portal)).toBe(false)
  }, 30_000)
})
