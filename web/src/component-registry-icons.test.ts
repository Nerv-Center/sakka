// The engine's component registry (engine/src/api/components.rs) names an
// icon class for each component, and ComponentsPage.vue applies it through a
// dynamic :class from /api/components. No scanned source contains those names,
// so the built CSS has a rule for them only if uno.config.ts safelists them.
// This test reads the registry as text and runs the real generator with the
// real config: it fails if any registry icon would have no rule in the build
// (name missing from the safelist, or not present in the icon set).
import { readFileSync } from 'node:fs'
import { dirname, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'
import { createGenerator } from 'unocss'
import unoConfig from '../uno.config'

const registryPath = resolve(dirname(fileURLToPath(import.meta.url)), '../../engine/src/api/components.rs')
const registry = readFileSync(registryPath, 'utf8')

describe('component registry icons', () => {
  it('every icon in the engine registry generates CSS', async () => {
    const icons = [...registry.matchAll(/\bicon: "([^"]*)"/g)].map((m) => m[1])
    const entries = registry.match(/^ +ComponentDef \{/gm) ?? []
    expect(entries.length, 'ComponentDef entries in the registry').toBeGreaterThan(0)
    expect(icons, 'every ComponentDef entry needs an icon string literal').toHaveLength(entries.length)

    const uno = await createGenerator(unoConfig)
    // Empty input: only the config itself can produce these rules.
    const { css } = await uno.generate('', { preflights: false })
    const missing = icons.filter((icon) => !css.includes(`.${icon}{`) && !css.includes(`.${icon},`))
    expect(missing, 'registry icons with no generated rule').toEqual([])
  })
})
