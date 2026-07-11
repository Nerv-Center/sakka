// Icon classes referenced from .ts data registries (atoms.ts,
// kanri/shell-nav-map.ts, component-editors/*, ...) only reach the built CSS
// because uno.config.ts scans src/**/*.ts in content.pipeline — the default
// pipeline extracts templates only, so a registry icon would be invisible in
// dev AND prod (that's how the Portal/Encoder-Queue/Components icons broke).
// This test reproduces the failure mode in-process: it runs the real generator
// with the real config over the real registry sources, and fails if any
// registry icon's rule would be missing from the build (pipeline entry
// removed, file moved, or icon name not present in the icon set).
import { describe, expect, it } from 'vitest'
import { createGenerator } from 'unocss'
import unoConfig from '../uno.config'
import { atoms } from './atoms'
import { HOUSE_DOMAINS, SPACE_DOMAINS } from './kanri/shell-nav-map'
import { groups as cardEditorGroups } from './components/component-editors/cards'
import { groups as compareEditorGroups } from './components/component-editors/compare'
// Raw sources of the known icon-bearing registries (extend when a new registry
// gains icons) — the generator must extract the icons from these exact texts.
import atomsRaw from './atoms.ts?raw'
import navMapRaw from './kanri/shell-nav-map.ts?raw'
import cardsRaw from './components/component-editors/cards.ts?raw'
import compareRaw from './components/component-editors/compare.ts?raw'

const REGISTRY_SOURCES: Record<string, string> = {
  'src/atoms.ts': atomsRaw,
  'src/kanri/shell-nav-map.ts': navMapRaw,
  'src/components/component-editors/cards.ts': cardsRaw,
  'src/components/component-editors/compare.ts': compareRaw,
}

function registryIcons(): string[] {
  const domainIcons = [...HOUSE_DOMAINS, ...SPACE_DOMAINS].flatMap((d) => [
    d.icon,
    ...d.groups.flatMap((g) => g.views.map((v) => v.icon)),
  ])
  const atomIcons = atoms.map((a) => a.icon)
  const editorIcons = [...cardEditorGroups, ...compareEditorGroups].map((g) => g.icon ?? '')
  return [...new Set([...atomIcons, ...domainIcons, ...editorIcons])].filter(Boolean)
}

describe('ts-registry icons', () => {
  it('the UnoCSS content pipeline scans src .ts files', () => {
    const pipeline = unoConfig.content?.pipeline
    const patterns = typeof pipeline === 'object' ? (pipeline?.include ?? []) : []
    const strings = (Array.isArray(patterns) ? patterns : [patterns]).filter(
      (p): p is string => typeof p === 'string',
    )
    expect(strings, 'src/**/*.ts must stay in uno.config content.pipeline.include').toContain(
      'src/**/*.ts',
    )
  })

  it('every registry icon generates CSS from the scanned sources', async () => {
    const uno = await createGenerator(unoConfig)
    let css = ''
    for (const [id, source] of Object.entries(REGISTRY_SOURCES)) {
      const { css: generated } = await uno.generate(source, { id, preflights: false })
      css += generated
    }
    for (const icon of registryIcons()) {
      const found = css.includes(`.${icon}{`) || css.includes(`.${icon},`)
      expect(found, `.${icon} must be generated (valid icon name, extractable literal)`).toBe(true)
    }
  })
})
