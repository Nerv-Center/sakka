import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import type { APIResponse } from '@playwright/test'
import { test, expect, type APIRequestContext, type Page } from './fixtures'
import { finishBuildId } from './_build'
import { removePortalSpace, seedPortalSpace } from './_portal'

// The built-in skins select every element by its old name and its standard
// name, so either name alone gives the look both give.

const standard = JSON.parse(readFileSync(fileURLToPath(new URL('./data/css-standard.json', import.meta.url)), 'utf8')) as {
  legacy: { class: string; reason: string }[]
}

const SKINS = ['terminal', 'codex', 'editorial']
const SECTION_STYLES = ['grid', 'list', 'masonry', 'columns', 'hero', 'lead']
const POSTS = ['css-standard-skins-first', 'css-standard-skins-second', 'css-standard-skins-third']

type Pair = [legacy: string, name: string]

const SHELL: Pair[] = [
  ['page-bg', 'sakka-page'],
  ['site-header', 'sakka-site-header'],
  ['site-nav', 'sakka-site-header-nav'],
  ['site-title', 'sakka-site-header-title'],
  ['nav-toggle', 'sakka-site-header-menu-toggle'],
  ['theme-toggle', 'sakka-site-header-theme-toggle'],
  ['search-trigger', 'sakka-site-header-search-trigger'],
  ['site-footer', 'sakka-site-footer'],
  ['footer-powered', 'sakka-site-footer-powered'],
]
const POST_PAGE: Pair[] = [
  ['post', 'sakka-post'],
  ['post-header', 'sakka-post-header'],
  ['breadcrumb', 'sakka-post-breadcrumb'],
  ['post-meta', 'sakka-post-meta'],
  ['read-time', 'sakka-post-read-time'],
  ['tags', 'sakka-post-tags'],
  ['tag', 'sakka-post-tag'],
  ['post-body', 'sakka-prose'],
  ['post-nav', 'sakka-post-nav'],
  ['post-nav-prev', 'sakka-post-nav-prev'],
  ['post-nav-next', 'sakka-post-nav-next'],
  ['toc-float', 'sakka-toc'],
  ['toc-float-label', 'sakka-toc-label'],
]
const SPACE_PAGE: Pair[] = [
  ...SECTION_STYLES.map((style): Pair => [`section--${style}`, `sakka-card-list--${style}`]),
  ['section-item', 'sakka-card'],
  ['item-title', 'sakka-card-title'],
  ['item-meta', 'sakka-card-meta'],
  ['item-desc', 'sakka-card-desc'],
  ['item-media', 'sakka-card-media'],
  ['item-eyebrow', 'sakka-card-eyebrow'],
  ['broadsheet-masthead', 'sakka-masthead'],
  ['dateline', 'sakka-masthead-dateline'],
]
const INDEX_PAGE: Pair[] = [
  ['space-header', 'sakka-space-header'],
  ['space-header-desc', 'sakka-space-header-desc'],
]

async function finishSave(request: APIRequestContext, response: APIResponse) {
  expect(response.ok(), await response.text()).toBe(true)
  const { build_id: buildId } = await response.json() as { build_id?: string }
  expect((await finishBuildId(request, buildId!)).status).toBe('succeeded')
}

async function look(page: Page, pairs: Pair[]) {
  return page.evaluate((names) => {
    const read = (el: Element, pseudo?: string) => {
      const s = getComputedStyle(el, pseudo)
      return [
        s.content, s.display, s.position, s.margin, s.padding, s.borderTop, s.borderLeft, s.borderRadius, s.backgroundColor,
        s.color, s.fontFamily, s.fontSize, s.fontWeight, s.letterSpacing, s.textTransform, s.boxShadow, s.opacity,
      ].join(' | ')
    }
    const out: Record<string, string> = {}
    for (const name of names) {
      for (const [index, el] of [...document.querySelectorAll(`[data-probe~="${name}"]`)].slice(0, 2).entries()) {
        out[`${name} ${index}`] = read(el)
        out[`${name} ${index} ::before`] = read(el, '::before')
        out[`${name} ${index} ::after`] = read(el, '::after')
      }
    }
    return out
  }, pairs.map(([, name]) => name))
}

/** With either set of names stripped, every element keeps the look it has with both. */
async function expectTwins(page: Page, path: string, pairs: Pair[], minimum: number, strip: readonly (0 | 1)[] = [0, 1]) {
  for (const stripped of strip) {
    await page.goto(path, { waitUntil: 'networkidle' })
    await page.addStyleTag({ content: '*, *::before, *::after { transition: none !important; animation: none !important }' })
    await page.evaluate((list) => {
      // Elements are marked before a name goes, so the same ones are read after it.
      for (const [, name] of list) {
        for (const el of document.querySelectorAll(`.${name}`)) {
          el.setAttribute('data-probe', `${el.getAttribute('data-probe') ?? ''} ${name}`.trim())
        }
      }
    }, pairs)
    const both = await look(page, pairs)
    expect(Object.keys(both).length, `${path} probes`).toBeGreaterThanOrEqual(minimum)
    await page.evaluate((names) => {
      for (const name of names) {
        for (const el of document.querySelectorAll(`.${name}`)) el.classList.remove(name)
      }
    }, pairs.map((pair) => pair[stripped]))
    expect(await look(page, pairs), `${path} with the ${stripped ? 'standard' : 'old'} names stripped`).toEqual(both)
  }
}

test.describe('Built-in skins', () => {
  let previous = ''
  let space = ''

  test.beforeAll(async ({ request }) => {
    const sections = [
      { id: 'masthead', name: 'Masthead', type: 'masthead' },
      ...SECTION_STYLES.map((style) => ({ id: style, name: style, type: 'posts', presentation: { kind: 'section', style } })),
    ]
    // A worker that restarts keeps its server, so the name is new each time.
    space = await seedPortalSpace(request, `CSS standard skins ${crypto.randomUUID().slice(0, 8)}`, POSTS, sections, 'Sample')
    const response = await request.get('/api/settings/instance')
    const { values } = await response.json() as { values: Record<string, unknown> }
    const value = values['site.default_theme']
    previous = typeof value === 'string' ? value : ''
  })

  test.afterAll(async ({ request }) => {
    await finishSave(request, await request.patch('/api/settings/instance', { data: { 'site.default_theme': previous } }))
    await removePortalSpace(request, space, POSTS)
  })

  for (const skin of SKINS) {
    test(`${skin}_selectors_match_their_old_twins`, async ({ page, request }) => {
      test.setTimeout(240_000)
      await finishSave(request, await request.patch('/api/settings/instance', { data: { 'site.default_theme': skin } }))
      await expectTwins(page, '/blogs/example/general/hello-world/', [...SHELL, ...POST_PAGE], 40)
      // The base theme's section styles use the old names only, so stripping those changes the look.
      await expectTwins(page, `/blogs/${space}/`, [...SHELL, ...SPACE_PAGE], 40, [1])
      await expectTwins(page, '/blogs/example/', [...SHELL, ...INDEX_PAGE], 20)
    })
  }

  test('renamed_classes_sit_on_the_same_element_as_their_twin', async ({ page }) => {
    const renamed = standard.legacy.flatMap(({ class: old, reason }) => {
      const match = /^Old name of (\S+), kept on the same element\.$/.exec(reason)
      return match ? [[old, match[1]!]] : []
    })
    expect(renamed.length).toBeGreaterThan(100)
    for (const path of ['/', '/blogs/', '/blogs/example/', '/blogs/example/general/', '/blogs/example/general/hello-world/', `/blogs/${space}/`]) {
      await page.goto(path, { waitUntil: 'networkidle' })
      const alone = await page.evaluate((pairs) => pairs.flatMap(([old, name]) => (
        [...document.querySelectorAll(`.${CSS.escape(old!)}`)].some((el) => !el.classList.contains(name!)) ? [old!] : []
      )), renamed)
      expect(alone, path).toEqual([])
    }
  })
})
