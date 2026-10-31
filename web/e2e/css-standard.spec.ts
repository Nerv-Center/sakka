import { readFileSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import type { APIResponse } from '@playwright/test'
import { test, expect, workerServer, type APIRequestContext, type Page } from './fixtures'
import { finishBuildId, rebuild } from './_build'
import { heroSection, removePortalSpace, seedPortalSpace } from './_portal'
import { deletePost, seedPost } from './_helpers'

// Checks public pages against the CSS standard exported by
// `cargo test -p sakka-css export_standard -- --ignored`.

// Series and references are only read from the post file; the API does not set them.
function writeSeededPost(slug: string, title: string, date: string, frontmatter: string[], body: string) {
  const file = join(dirname(workerServer().dbPath), 'content', 'example', 'general', `${slug}.typ`)
  writeFileSync(file, ['---', `title = "${title}"`, `date = "${date}"`, ...frontmatter, '---', '', body, ''].join('\n'))
}

async function finishSave(request: Parameters<typeof finishBuildId>[0], response: APIResponse) {
  expect(response.ok(), await response.text()).toBe(true)
  const { build_id: buildId } = await response.json() as { build_id?: string }
  expect(buildId).toBeTruthy()
  expect((await finishBuildId(request, buildId!)).status).toBe('succeeded')
}

interface Named { name: string; class: string }
// A part is a class, or an element inside the object that content writes.
type Part = { name: string; class: string } | { name: string; selector: string }
interface StandardObject { name: string; class: string; parts: Part[]; variants: Named[] }
interface Standard { objects: StandardObject[]; legacy: { class: string; reason: string }[] }

const standard: Standard = JSON.parse(
  readFileSync(fileURLToPath(new URL('./data/css-standard.json', import.meta.url)), 'utf8'),
)

// Each object task adds the objects its pages must show, and the parts that
// must appear at least once. Keep one entry per page and extend it: two
// entries for the same path would repeat a describe title, which Playwright
// rejects.
// The logo, the footer links, the backdrop and the decoration layers are not
// required: the seeded pages do not render them by default. The backdrop and
// decoration parts are placed by the page layer of a later step, so checking
// where they sit is deferred; the logo has its own test below.
const SHELL_PARTS = [
  'site-header-nav', 'site-header-title', 'site-header-links', 'site-header-link',
  'site-header-menu-toggle', 'site-header-theme-toggle', 'site-header-search-trigger',
  'site-footer-text', 'site-footer-powered',
]
// The seeded spaces have no cover, so space cards show the nameplate and no
// media; the seeded post has no cover, so its card has no body or media.
const SPACE_CARD_PARTS = [
  'card-body', 'card-nameplate', 'card-nameplate-text', 'card-nameplate-tagline',
  'card-title', 'card-desc', 'card-footer',
]
const SHELL_OBJECTS = ['page', 'content', 'site-header', 'site-footer']
// Seeded by the beforeAll below. A new space has one category, so the top bar
// has no category links; the posts have no tags or summary, so items have no
// kicker or summary. The render tests cover those parts.
const HERO_POSTS = ['css-standard-hero-one', 'css-standard-hero-two']
const CAROUSEL_HERO = 'css-standard-carousel-hero'
const FOCUS_HERO = 'css-standard-focus-hero'
const CAROUSEL_POST = 'css-standard-carousel'
const COMPONENT_POST = 'css-standard-components-post'
const FULL_POST = 'css-standard-full-post'
const FIRST_POST = 'css-standard-first-post'
const LAST_POST = 'css-standard-last-post'
const PLAIN_PAGE = 'css-standard-plain-page'
const PROSE_SPACE = 'css-standard-prose'
const COMPONENTS_SPACE = 'css-standard-components'
const INDEX_SPACE = 'css-standard-index'
const WIKI_SPACE = 'css-standard-wiki'
const NOTES_SPACE = 'css-standard-notes'
const DIRECTORY_PARTS = ['directory-header', 'directory-count', 'directory-search']
const INDEX_POSTS = Array.from({ length: 11 }, (_, i) => `css-standard-index-post-${i + 1}`)
const PROSE_HTML = '<blockquote><p>Quote</p></blockquote><pre><code>code</code></pre><table><tbody><tr><td>Cell</td></tr></tbody></table><figure><img src="/a.png" alt=""><figcaption>Caption</figcaption></figure>'
const TALL_ICON = '/media/css-standard-tall-icon.svg'
const PROSE_ELEMENTS = ['blockquote', 'code', 'table', 'figure', 'figcaption']
const FULL_POST_BODY = `#import "sakka.typ": media

== First heading

#quote(block: true)[A quote]

== Second heading

\`inline\`

\`\`\`rust
fn main() {}
\`\`\`

#table(columns: 2, [a], [b])

#media("a.png", caption: [A caption])
`
const COMPONENT_POST_BODY = `#import "sakka.typ": spoiler, compare, media

#spoiler[Blurred]

#spoiler(style: "mosaic")[Mosaic]

#spoiler(style: "censored")[Censored]

#spoiler(style: "block")[Block]

Text #spoiler(style: "redacted")[redacted] text.

#compare("a.mp4", "b.mp4", label-before: "Before", label-after: "After")

#media("a.png", caption: [A caption])
`
const HERO_FRAME_PARTS = [
  'hero-stage', 'hero-deco', 'hero-topbar', 'hero-brand', 'hero-scroll-cue', 'hero-mascot',
  'hero-item', 'hero-media', 'hero-title',
]
export const REQUIRED_OBJECTS: { page: string; objects: string[]; parts?: string[]; elements?: string[] }[] = [
  {
    page: '/',
    objects: [...SHELL_OBJECTS, 'card', 'card-list'],
    parts: [...SHELL_PARTS, ...SPACE_CARD_PARTS],
  },
  // The example blog's index shows its default grid post section.
  {
    page: '/blogs/example/',
    objects: [...SHELL_OBJECTS, 'card', 'card-list'],
    parts: [...SHELL_PARTS, 'card-body', 'card-title', 'card-meta'],
  },
  {
    page: '/blogs/example/general/',
    objects: [...SHELL_OBJECTS, 'card', 'card-list'],
    parts: [...SHELL_PARTS, 'card-title', 'card-meta'],
  },
  {
    page: '/blogs/',
    objects: [...SHELL_OBJECTS, 'card', 'card-list', 'directory'],
    parts: [...SHELL_PARTS, ...SPACE_CARD_PARTS, ...DIRECTORY_PARTS],
  },
  {
    page: '/wikis/',
    objects: [...SHELL_OBJECTS, 'directory'],
    parts: DIRECTORY_PARTS,
  },
  {
    page: '/notes/',
    objects: [...SHELL_OBJECTS, 'directory'],
    parts: DIRECTORY_PARTS,
  },
  // A space with a description and a second category shows the whole header.
  {
    page: `/blogs/${INDEX_SPACE}/`,
    objects: [...SHELL_OBJECTS, 'space-header'],
    parts: ['space-header-title', 'space-header-desc', 'space-header-subnav'],
  },
  // The category has two pages of posts: the first has a next link, the second a previous one.
  {
    page: `/blogs/${INDEX_SPACE}/general/`,
    objects: [...SHELL_OBJECTS, 'pagination'],
    parts: ['pagination-info', 'pagination-next'],
  },
  {
    page: `/blogs/${INDEX_SPACE}/general/page/2/`,
    objects: [...SHELL_OBJECTS, 'pagination'],
    parts: ['pagination-prev', 'pagination-info'],
  },
  {
    page: '/blogs/example/general/hello-world/',
    objects: SHELL_OBJECTS,
    parts: SHELL_PARTS,
  },
  {
    page: `/blogs/${CAROUSEL_HERO}/`,
    objects: [...SHELL_OBJECTS, 'hero', 'carousel'],
    parts: [
      'hero--carousel', ...HERO_FRAME_PARTS, 'hero-panel', 'hero-caption', 'hero-cta',
      'carousel-viewport', 'carousel-track', 'carousel-slide', 'carousel-prev', 'carousel-next',
      'carousel-dots', 'carousel-dot', 'carousel-pause',
    ],
  },
  {
    page: `/blogs/${FOCUS_HERO}/`,
    objects: [...SHELL_OBJECTS, 'hero', 'masthead'],
    parts: [
      'hero--focus', ...HERO_FRAME_PARTS, 'hero-meta', 'hero-lead', 'hero-side', 'hero-index', 'hero-index-item',
      'masthead-dateline',
    ],
  },
  {
    page: `/blogs/example/general/${CAROUSEL_POST}/`,
    objects: [...SHELL_OBJECTS, 'carousel'],
    parts: ['carousel-track', 'carousel-slide', 'carousel-prev', 'carousel-next', 'carousel-dots', 'carousel-dot'],
  },
  {
    page: `/blogs/example/general/${COMPONENT_POST}/`,
    objects: [...SHELL_OBJECTS, 'spoiler', 'compare', 'figure'],
    parts: [
      'spoiler--blur', 'spoiler--mosaic', 'spoiler--censored', 'spoiler--redacted',
      'spoiler-toggle', 'spoiler-wrap', 'spoiler-body', 'spoiler-button', 'spoiler-button-label',
      'spoiler-rehide', 'spoiler-redacted', 'spoiler-redacted-text',
      'compare-before', 'compare-after', 'compare-label', 'compare-play', 'compare-handle',
      'compare-handle-line', 'compare-handle-thumb',
    ],
  },
  {
    page: `/blogs/${COMPONENTS_SPACE}/`,
    objects: [...SHELL_OBJECTS, 'tabs', 'video', 'gallery', 'button-row'],
    parts: [
      'tabs-list', 'tabs-tab', 'tabs-panel', 'video-open', 'video-link', 'gallery-item',
      'button-row-button',
    ],
  },
  {
    page: `/blogs/example/general/${FULL_POST}/`,
    objects: [...SHELL_OBJECTS, 'post', 'prose', 'toc'],
    parts: [
      'post-cover', 'post-header', 'post-breadcrumb', 'post-title', 'post-meta', 'post-read-time',
      'post-tags', 'post-tag', 'post-series', 'post-license', 'post-nav', 'post-nav-prev', 'post-nav-next',
      'post-backlinks', 'toc-label', 'toc-item',
    ],
    elements: PROSE_ELEMENTS,
  },
  {
    page: `/blogs/${PROSE_SPACE}/`,
    objects: [...SHELL_OBJECTS, 'prose'],
    elements: PROSE_ELEMENTS,
  },
  {
    page: `/${PLAIN_PAGE}/`,
    objects: [...SHELL_OBJECTS, 'prose'],
    elements: PROSE_ELEMENTS,
  },
]

test.beforeAll(async ({ request }) => {
  // A worker that restarts after a failure keeps its server.
  await removePortalSpace(request, CAROUSEL_HERO, HERO_POSTS)
  await removePortalSpace(request, FOCUS_HERO, HERO_POSTS)
  const hero = { decorator: 'rune', top_bar: true, hero_image: 'mascot.png' }
  expect(await seedPortalSpace(request, 'CSS standard carousel hero', HERO_POSTS, [
    heroSection({ ...hero, hero_style: 'carousel' }),
  ])).toBe(CAROUSEL_HERO)
  expect(await seedPortalSpace(request, 'CSS standard focus hero', HERO_POSTS, [
    { id: 'masthead', name: 'Masthead', type: 'masthead' },
    heroSection({ ...hero, hero_style: 'focus' }),
    { ...heroSection({ ...hero, hero_style: 'focus' }), id: 'second-hero' },
  ], 'A space with a focus hero')).toBe(FOCUS_HERO)
  await seedPost(CAROUSEL_POST, 'CSS standard carousel', {
    body: '#import "sakka.typ": carousel\n\n#carousel([One], [Two])\n',
  })
  await seedPost(COMPONENT_POST, 'CSS standard components', { body: COMPONENT_POST_BODY })
  await seedPost(FIRST_POST, 'CSS standard first post')
  await seedPost(FULL_POST, 'CSS standard full post')
  await seedPost(LAST_POST, 'CSS standard last post')
  writeSeededPost(FIRST_POST, 'CSS standard first post', '2020-01-01', [
    `refs = ["example/general/${FULL_POST}"]`, 'series = "css-standard"', 'episode = 1',
  ], 'Content.')
  writeSeededPost(LAST_POST, 'CSS standard last post', '2020-01-03', [], 'Content.')
  writeSeededPost(FULL_POST, 'CSS standard full post', '2020-01-02', [
    'tags = ["alpha", "beta"]', 'series = "css-standard"', 'episode = 2', 'cover = "cover.png"',
    'license = "All rights reserved"',
  ], FULL_POST_BODY)
  await removePortalSpace(request, PROSE_SPACE, [])
  expect(await seedPortalSpace(request, 'CSS standard prose', [], [
    { id: 'prose', name: 'Prose', type: 'text', body: PROSE_HTML },
    { id: 'sized', name: 'Sized', type: 'text', body: '<p>Sized</p>', css: '& { font-size: 2rem }', css_enabled: true },
  ])).toBe(PROSE_SPACE)
  await removePortalSpace(request, COMPONENTS_SPACE, [])
  expect(await seedPortalSpace(request, 'CSS standard components', [], [
    {
      id: 'gallery', name: 'Gallery', type: 'gallery',
      images: [{ src: '/media/a.jpg', alt: 'A', caption: 'A' }],
    },
    {
      id: 'video', name: 'Video', type: 'video', title: 'Trailer',
      url: 'https://youtu.be/abcdefghijk', presentation: 'overlay',
    },
    {
      id: 'tabs', name: 'Tabs', type: 'tabs',
      tabs: [
        { id: 'one', label: 'One', sections: [{ id: 'one-text', name: 'One', type: 'text', body: '<p>One</p>' }] },
        { id: 'two', label: 'Two', sections: [{ id: 'two-text', name: 'Two', type: 'text', body: '<p>Two</p>' }] },
      ],
    },
    { id: 'buttons', name: 'Buttons', type: 'buttons', body: '<p>Go</p>', items: [{ label: 'Play', url: 'https://example.com/' }] },
  ])).toBe(COMPONENTS_SPACE)
  await removePortalSpace(request, INDEX_SPACE, INDEX_POSTS)
  // A space without a published page renders the space index template.
  const indexSpace = await request.post('/api/spaces', {
    data: { name: 'CSS standard index', description: 'A space with two categories', space_type: 'blog', visibility: 'public' },
  })
  expect(indexSpace.ok(), await indexSpace.text()).toBe(true)
  expect((await indexSpace.json() as { slug: string }).slug).toBe(INDEX_SPACE)
  for (const post of INDEX_POSTS) await seedPost(post, post, { space: INDEX_SPACE })
  const category = await request.post(`/api/spaces/${INDEX_SPACE}/categories`, { data: { name: 'Extra' } })
  expect(category.ok(), await category.text()).toBe(true)
  for (const [slug, type] of [[WIKI_SPACE, 'wiki'], [NOTES_SPACE, 'notes']]) {
    await request.delete(`/api/spaces/${slug}`)
    const typed = await request.post('/api/spaces', { data: { name: `CSS standard ${type}`, space_type: type, visibility: 'public' } })
    expect(typed.ok(), await typed.text()).toBe(true)
    expect((await typed.json() as { slug: string }).slug).toBe(slug)
  }
  await request.delete(`/api/admin/pages/${PLAIN_PAGE}`)
  const created = await request.post('/api/admin/pages', {
    data: { slug: PLAIN_PAGE, title: 'CSS standard plain page', template: 'blank-block' },
  })
  expect(created.ok(), await created.text()).toBe(true)
  const updated = await request.put(`/api/admin/pages/${PLAIN_PAGE}`, {
    data: {
      title: 'CSS standard plain page', mode: 'block', layout: 'default', in_nav: false, nav_order: 0,
      body: [
        { type: 'text', heading: 'Prose', body: PROSE_HTML },
        { type: 'links', items: [{ label: 'Tall icon', url: '/', icon: TALL_ICON }] },
      ],
    },
  })
  expect(updated.ok(), await updated.text()).toBe(true)
  await rebuild(request)
})

test.afterAll(async ({ request }) => {
  await request.delete(`/api/admin/pages/${PLAIN_PAGE}`)
  await removePortalSpace(request, PROSE_SPACE, [])
  await removePortalSpace(request, COMPONENTS_SPACE, [])
  await removePortalSpace(request, INDEX_SPACE, INDEX_POSTS)
  await request.delete(`/api/spaces/${WIKI_SPACE}`)
  await request.delete(`/api/spaces/${NOTES_SPACE}`)
  for (const post of [FIRST_POST, FULL_POST, LAST_POST]) await deletePost(post)
  await deletePost(CAROUSEL_POST)
  await deletePost(COMPONENT_POST)
  await removePortalSpace(request, CAROUSEL_HERO, HERO_POSTS)
  await removePortalSpace(request, FOCUS_HERO, HERO_POSTS)
})

// Parts the page's scripts add beside the object, not inside it: the backdrop
// and the decoration layers sit next to the page background.
// A redacted spoiler is an inline span with no block around it: it takes the
// part and variant classes, and not the object class that scripts and saved
// rules read as a block spoiler.
// The video dialog opens on the page body, outside the video.
const SIBLING_PARTS = new Set([
  'sakka-page-backdrop', 'sakka-page-decoration', 'sakka-spoiler-redacted', 'sakka-spoiler-redacted-text',
  'sakka-video-dialog', 'sakka-video-close',
  // The category links follow the header block and show when the space has a masthead or hero instead.
  'sakka-space-header-subnav',
])
const OBJECTLESS_VARIANTS = new Set(['sakka-spoiler--redacted'])

const standardClasses = new Set(
  standard.objects.flatMap((o) => [
    o.class, ...o.parts.flatMap((p) => ('class' in p ? [p.class] : [])), ...o.variants.map((v) => v.class),
  ]),
)

// The admin bar is not themeable and stays outside the standard.
const EXCLUDED_PREFIXES = ['sakka-bar']

function isAllowed(cls: string): boolean {
  if (standardClasses.has(cls)) return true
  if (EXCLUDED_PREFIXES.some((p) => cls.startsWith(p))) return true
  return standard.legacy.some((l) =>
    l.class.endsWith('-*') ? cls.startsWith(l.class.slice(0, -1)) : cls === l.class,
  )
}

for (const { page: path, objects, parts = [], elements = [] } of REQUIRED_OBJECTS) {
  const required = standard.objects.filter((o) => objects.includes(o.name))

  test.describe(`CSS standard on ${path}`, () => {
    test.beforeEach(async ({ page }) => {
      await page.goto(path, { waitUntil: 'load' })
    })

    test('every required object appears', async ({ page }) => {
      for (const name of objects) {
        await expect(page.locator(`.sakka-${name}`).first(), `sakka-${name}`).toBeAttached()
      }
    })

    test('every required part appears', async ({ page }) => {
      for (const name of parts) {
        await expect(page.locator(`.sakka-${name}`).first(), `sakka-${name}`).toBeAttached()
      }
    })

    test('every required prose element appears', async ({ page }) => {
      for (const element of elements) {
        await expect(page.locator(`.sakka-prose ${element}`).first(), element).toBeAttached()
      }
    })

    test('every sakka class is in the standard', async ({ page }) => {
      const classes = await page.evaluate(() => {
        const found = new Set<string>()
        for (const el of document.querySelectorAll('[class]')) {
          for (const c of el.classList) if (c.startsWith('sakka-')) found.add(c)
        }
        return [...found]
      })
      expect(classes.filter((c) => !isAllowed(c))).toEqual([])
    })

    test('parts sit inside their object', async ({ page }) => {
      for (const o of required) {
        const classParts = o.parts.flatMap((p) => ('class' in p ? [p] : []))
        for (const part of classParts.filter((p) => !SIBLING_PARTS.has(p.class))) {
          const outside = await page.evaluate(
            ({ partClass, objectClass }) =>
              [...document.querySelectorAll(`.${partClass}`)].filter((el) => !el.closest(`.${objectClass}`)).length,
            { partClass: part.class, objectClass: o.class },
          )
          expect(outside, `${part.class} outside ${o.class}`).toBe(0)
        }
      }
    })

    test('variants sit on their object', async ({ page }) => {
      for (const o of required) {
        for (const variant of o.variants.filter((v) => !OBJECTLESS_VARIANTS.has(v.class))) {
          const bare = await page.evaluate(
            ({ variantClass, objectClass }) =>
              [...document.querySelectorAll(`.${variantClass}`)].filter((el) => !el.classList.contains(objectClass)).length,
            { variantClass: variant.class, objectClass: o.class },
          )
          expect(bare, `${variant.class} without ${o.class}`).toBe(0)
        }
      }
    })
  })
}

// A saved site snippet that selects a legacy shell class keeps applying: the
// legacy classes stay in the markup next to the standard ones.
test.describe('Legacy shell selectors', () => {
  test.afterAll(async ({ request }) => {
    await finishSave(request, await request.patch('/api/settings/instance', { data: { 'site.custom_snippets': '[]' } }))
  })

  test('legacy_snippet_selectors_still_match', async ({ page, request }) => {
    const snippets = [{
      id: crypto.randomUUID(), name: 'legacy-shell', type: 'css', enabled: true, sort_order: 0,
      code: '.site-header{outline:3px solid rgb(1, 2, 3)}',
    }]
    await finishSave(request, await request.patch('/api/settings/instance', {
      data: { 'site.custom_snippets': JSON.stringify(snippets) },
    }))
    await page.goto(`/?_cb=${Date.now()}`, { waitUntil: 'load' })
    const header = page.locator('.sakka-site-header')
    await expect(header).toBeAttached()
    expect(await header.evaluate((el) => {
      const s = getComputedStyle(el)
      return `${s.outlineWidth} ${s.outlineStyle} ${s.outlineColor}`
    })).toBe('3px solid rgb(1, 2, 3)')
    expect(await header.evaluate((el) => el.classList.contains('site-header'))).toBe(true)
    for (const legacy of ['.site-nav', '.site-title', '.nav-toggle', '.footer-title']) {
      await expect(page.locator(legacy), legacy).toBeAttached()
    }
  })
})

/** Run `check` with each built-in skin as the site's theme, then put the theme back. */
async function inEachSkin(request: APIRequestContext, check: () => Promise<void>) {
  const setTheme = async (theme: unknown) => finishSave(request, await request.patch('/api/settings/instance', { data: { 'site.default_theme': theme } }))
  const { values } = await (await request.get('/api/settings/instance')).json() as { values: Record<string, unknown> }
  try {
    for (const [skin, variable] of [['terminal', '--tp-bg'], ['codex', '--cx-gold'], ['editorial', '--ed-paper']] as const) {
      await setTheme(skin)
      expect(await (await request.get('/static/style.css')).text(), skin).toContain(`${variable}:`)
      await check()
    }
  } finally {
    await setTheme(values['site.default_theme'] ?? '')
  }
}

test('prose_styles_apply_to_page_content', async ({ page, request }) => {
  test.setTimeout(240_000)
  const look = (el: Element) => {
    const s = getComputedStyle(el)
    return `${s.borderLeftWidth} ${s.borderLeftStyle} ${s.borderLeftColor}`
  }
  const samePages = async (selector: string) => {
    await page.goto(`/blogs/example/general/${FULL_POST}/`, { waitUntil: 'load' })
    const inPost = await page.locator(`.post-body ${selector}`).first().evaluate(look)
    for (const path of [`/blogs/${PROSE_SPACE}/`, `/${PLAIN_PAGE}/`]) {
      await page.goto(path, { waitUntil: 'load' })
      expect(await page.locator(`.page-content ${selector}`).first().evaluate(look), path).toBe(inPost)
    }
    return inPost
  }
  expect(await samePages('blockquote')).toMatch(/^3px solid/)
  await inEachSkin(request, async () => {
    await samePages('blockquote')
    // A rule on the post body stays on posts: page prose has its own wrapper's look.
    expect(await page.locator('.page-content .sakka-prose').first().evaluate((el) => {
      const s = getComputedStyle(el)
      return [getComputedStyle(el, '::after').content, s.borderLeftWidth, s.paddingLeft, s.fontSize]
    })).toEqual(['none', '0px', '0px', '16px'])
  })
})

test('post_and_toc_parts_keep_their_legacy_classes', async ({ page }) => {
  await page.goto(`/blogs/example/general/${FULL_POST}/`, { waitUntil: 'load' })
  const pairs = [
    ['post-cover', 'sakka-post-cover'],
    ['read-time', 'sakka-post-read-time'],
    ['tags', 'sakka-post-tags'],
    ['tag', 'sakka-post-tag'],
    ['series-nav', 'sakka-post-series'],
    ['post-license', 'sakka-post-license'],
    ['post-nav-prev', 'sakka-post-nav-prev'],
    ['backlinks', 'sakka-post-backlinks'],
    ['toc-float', 'sakka-toc'],
    ['toc-float-label', 'sakka-toc-label'],
  ]
  for (const [legacy, name] of pairs) {
    const elements = page.locator(`.${name}`)
    await expect(elements.first(), name).toBeAttached()
    expect(await elements.count(), legacy).toBe(await page.locator(`.${name}.${legacy}`).count())
  }
})

test.describe('The figure style setting', () => {
  const CONFIG = '/api/components/figure/config?theme=vanilla-base'
  const frame = (el: Element) => {
    const s = getComputedStyle(el)
    return { padding: s.padding, background: s.backgroundColor, transform: s.transform }
  }
  const UNSTYLED = { padding: '0px', background: 'rgba(0, 0, 0, 0)', transform: 'none' }
  const POLAROID = {
    padding: '12px 12px 0px',
    background: 'rgb(255, 255, 255)',
    transform: expect.stringMatching(/^matrix/),
  }

  test.afterAll(async ({ request }) => {
    expect((await request.put(CONFIG, { data: { reset: ['style'] } })).ok()).toBe(true)
    await rebuild(request)
  })

  test('figure_style_setting_reaches_the_site', async ({ page, request }) => {
    const postPath = `/blogs/example/general/${FULL_POST}/`
    const figures = [
      { path: postPath, selector: '.post-body figure' },
      { path: `/blogs/${PROSE_SPACE}/`, selector: '.page-prose figure' },
      { path: `/${PLAIN_PAGE}/`, selector: '.page-block--text figure' },
    ]
    for (const { path, selector } of figures) {
      await page.goto(`${path}?_cb=${Date.now()}`, { waitUntil: 'load' })
      expect(await page.locator(selector).first().evaluate(frame), path).toEqual(UNSTYLED)
    }

    const saved = await request.put(CONFIG, { data: { set: { style: 'polaroid' } } })
    expect(saved.ok(), await saved.text()).toBe(true)
    await rebuild(request)

    // The markup has no style class: the setting reaches figures through the
    // stylesheet, so posts compiled earlier get it too.
    for (const { path, selector } of figures) {
      await page.goto(`${path}?_cb=${Date.now()}`, { waitUntil: 'load' })
      const figure = page.locator(selector).first()
      expect(await figure.evaluate(frame), path).toEqual(POLAROID)
      expect(await figure.evaluate((el) => el.className), path).not.toContain('figure-')
    }

    // Saved custom CSS comes after the setting, and wins at any weight.
    await finishSave(request, await request.patch('/api/settings/instance', {
      data: {
        'site.custom_snippets': JSON.stringify([{
          id: crypto.randomUUID(), name: 'figure', type: 'css', enabled: true, sort_order: 0,
          code: 'figure{padding:7px}',
        }]),
      },
    }))
    await page.goto(`${postPath}?_cb=${Date.now()}`, { waitUntil: 'load' })
    expect((await page.locator('.post-body figure').first().evaluate(frame)).padding).toBe('7px')
    await finishSave(request, await request.patch('/api/settings/instance', { data: { 'site.custom_snippets': '[]' } }))

    // Figures outside prose keep their look.
    await page.goto(`${postPath}?_cb=${Date.now()}`, { waitUntil: 'load' })
    expect(await page.locator('.post-cover').evaluate(frame)).toEqual(UNSTYLED)
    await page.goto(`/blogs/${COMPONENTS_SPACE}/?_cb=${Date.now()}`, { waitUntil: 'load' })
    expect(await page.locator('.page-gallery figure').first().evaluate(frame)).toEqual(UNSTYLED)

    // A figure that names its own style keeps it.
    await page.goto(`/blogs/${PROSE_SPACE}/?_cb=${Date.now()}`, { waitUntil: 'load' })
    const own = page.locator('.page-prose figure').first()
    await own.evaluate((el) => el.classList.add('figure-editorial'))
    expect((await own.evaluate(frame)).padding).toBe('16px')
    expect((await own.evaluate(frame)).transform).toBe('none')

    // Back to none: the next build removes it.
    expect((await request.put(CONFIG, { data: { set: { style: 'none' } } })).ok()).toBe(true)
    await rebuild(request)
    await page.goto(`${postPath}?_cb=${Date.now()}`, { waitUntil: 'load' })
    expect(await page.locator('.post-body figure').first().evaluate(frame)).toEqual(UNSTYLED)
  })

  test('figure_frames_keep_their_text_readable_in_a_dark_theme', async ({ page, request }) => {
    const luminance = ([r, g, b]: number[]) => {
      const linear = (c: number) => (c / 255 <= 0.03928 ? c / 255 / 12.92 : ((c / 255 + 0.055) / 1.055) ** 2.4)
      return 0.2126 * linear(r!) + 0.7152 * linear(g!) + 0.0722 * linear(b!)
    }
    const contrast = (a: number[], b: number[]) => {
      const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x) as [number, number]
      return (hi + 0.05) / (lo + 0.05)
    }
    const rgb = (color: string) => color.match(/[\d.]+/g)!.slice(0, 3).map(Number)
    await page.emulateMedia({ colorScheme: 'dark' })
    await page.addInitScript(() => {
      try { localStorage.setItem('theme', 'dark') } catch { /* the OS setting applies */ }
    })
    // The lightest colour each frame paints behind its text.
    for (const [style, paper] of [['polaroid', [255, 255, 255]], ['vintage', [245, 240, 232]]] as const) {
      expect((await request.put(CONFIG, { data: { set: { style } } })).ok()).toBe(true)
      await rebuild(request)
      await page.goto(`/blogs/${PROSE_SPACE}/?_cb=${Date.now()}`, { waitUntil: 'load' })
      const bodyColor = await page.evaluate(() => getComputedStyle(document.body).color)
      expect(contrast(rgb(bodyColor), [...paper]), 'the theme text is light').toBeLessThan(3)
      const { color, header } = await page.locator('.page-prose figure').first().evaluate((el) => {
        const text = document.createElement('p')
        text.textContent = 'A figure holding text'
        const table = document.createElement('table')
        table.innerHTML = '<thead><tr><th>Head</th></tr></thead>'
        el.prepend(text, table)
        const th = getComputedStyle(table.querySelector('th')!)
        return { color: getComputedStyle(text).color, header: { color: th.color, background: th.backgroundColor } }
      })
      expect(contrast(rgb(color), [...paper]), `${style} text colour ${color}`).toBeGreaterThanOrEqual(4.5)
      expect(contrast(rgb(header.color), rgb(header.background)), `${style} table header ${JSON.stringify(header)}`)
        .toBeGreaterThanOrEqual(4.5)
    }
    expect((await request.put(CONFIG, { data: { reset: ['style'] } })).ok()).toBe(true)
    await rebuild(request)
  })

  test('figure_style_rejects_a_hostile_value', async ({ page, request }) => {
    const hostile = 'polaroid}.hostile-marker{display:none}.x{'
    const rejected = await request.put(CONFIG, { data: { set: { style: hostile } } })
    expect(rejected.status()).toBe(400)
    const stored = await (await request.get(CONFIG)).text()
    expect(stored).not.toContain('hostile-marker')

    await rebuild(request)
    const css = await (await request.get(`/static/style.css?_cb=${Date.now()}`)).text()
    expect(css).not.toContain('hostile-marker')
    await page.goto(`/blogs/example/general/${FULL_POST}/?_cb=${Date.now()}`, { waitUntil: 'load' })
    expect(await page.locator('.post-body figure').first().evaluate(frame)).toEqual(UNSTYLED)
  })
})

test('content_components_keep_their_legacy_classes', async ({ page }) => {
  const pairs = async (list: string[][]) => {
    for (const [legacy, name] of list) {
      const elements = page.locator(`.${name}`)
      await expect(elements.first(), name).toBeAttached()
      expect(await elements.count(), legacy).toBe(await page.locator(`.${name}.${legacy}`).count())
    }
  }
  await page.goto(`/blogs/example/general/${COMPONENT_POST}/`, { waitUntil: 'load' })
  await pairs([
    ['sp-toggle', 'sakka-spoiler-toggle'], ['sp-wrap', 'sakka-spoiler-wrap'], ['sp-body', 'sakka-spoiler-body'],
    ['sp-btn', 'sakka-spoiler-button'], ['sp-btn-label', 'sakka-spoiler-button-label'],
    ['sp-rehide', 'sakka-spoiler-rehide'], ['sp-redacted', 'sakka-spoiler-redacted'],
    ['sp-redacted-text', 'sakka-spoiler-redacted-text'], ['compare-before', 'sakka-compare-before'],
    ['compare-after', 'sakka-compare-after'], ['compare-label', 'sakka-compare-label'],
    ['compare-play', 'sakka-compare-play'], ['compare-handle', 'sakka-compare-handle'],
    ['compare-handle-line', 'sakka-compare-handle-line'], ['compare-handle-thumb', 'sakka-compare-handle-thumb'],
  ])
  await expect(page.locator('.sp-redacted.sakka-spoiler')).toHaveCount(0)
  await page.goto(`/blogs/${COMPONENTS_SPACE}/`, { waitUntil: 'load' })
  await pairs([
    ['page-gallery', 'sakka-gallery'], ['page-video', 'sakka-video'], ['page-video-open', 'sakka-video-open'],
    ['page-video-link', 'sakka-video-link'], ['page-tabs', 'sakka-tabs'], ['page-buttons', 'sakka-button-row'],
    ['page-button', 'sakka-button-row-button'],
  ])
})

test('index_pages_keep_their_legacy_classes', async ({ page }) => {
  const pairs = async (list: string[][]) => {
    for (const [legacy, name] of list) {
      const elements = page.locator(`.${name}`)
      await expect(elements.first(), name).toBeAttached()
      expect(await elements.count(), legacy).toBe(await page.locator(`.${name}.${legacy}`).count())
    }
  }
  await page.goto(`/blogs/${INDEX_SPACE}/`, { waitUntil: 'load' })
  await pairs([
    ['space-header', 'sakka-space-header'], ['space-header-desc', 'sakka-space-header-desc'],
    ['space-subnav', 'sakka-space-header-subnav'], ['cat-nav', 'sakka-space-header-subnav'],
  ])
  await expect(page.locator('.sakka-space-header-title')).toHaveJSProperty('tagName', 'H1')
  await page.goto(`/blogs/${INDEX_SPACE}/general/page/2/`, { waitUntil: 'load' })
  await pairs([['pagination', 'sakka-pagination'], ['pagination-prev', 'sakka-pagination-prev'], ['pagination-info', 'sakka-pagination-info']])
  await page.goto(`/blogs/${INDEX_SPACE}/general/`, { waitUntil: 'load' })
  await pairs([['pagination-next', 'sakka-pagination-next']])
  await page.goto('/blogs/', { waitUntil: 'load' })
  await pairs([
    ['dir-page', 'sakka-directory'], ['dir-header', 'sakka-directory-header'], ['dir-count', 'sakka-directory-count'],
    ['dir-search', 'sakka-directory-search'],
  ])
  await expect(page.locator('input.dir-search-input')).toHaveCount(1)
})

test('video_overlay_parts_keep_their_look', async ({ page }) => {
  await page.goto(`/blogs/${COMPONENTS_SPACE}/`, { waitUntil: 'load' })
  await page.locator('.sakka-video-open').click()
  const dialog = page.locator('dialog.page-video-dialog.sakka-video-dialog')
  await expect(dialog).toBeVisible()
  const close = dialog.locator('.page-video-close.sakka-video-close')
  await expect(close).toBeVisible()
  expect(await dialog.evaluate((el) => getComputedStyle(el).backgroundColor)).toBe('rgb(17, 17, 17)')
  await close.click()
  await expect(dialog).toHaveCount(0)
})

// Either set of names alone gives the look both give: a standard selector that
// is missing fails with the old names stripped, and one that matches too much
// fails with the standard names stripped.
async function checkTwins(
  page: Page,
  path: string,
  names: Record<'legacy' | 'standard', string[]>,
  probes: string[],
  drive?: () => Promise<void>,
) {
  for (const [stripped, classes] of Object.entries(names)) {
    await page.goto(path, { waitUntil: 'load' })
    await page.addStyleTag({ content: '*, *::before { transition: none !important }' })
    await drive?.()
    const elements = await page.evaluateHandle((selectors) => selectors.map((selector) => document.querySelector(selector)), probes)
    const missing = await elements.evaluate((list, selectors) => selectors.filter((_, i) => !list[i]), probes)
    expect(missing, 'probes on the page').toEqual([])
    const snapshot = () => elements.evaluate((list, selectors) => selectors.map((selector, index) => {
      const el = list[index]!
      const s = getComputedStyle(el)
      const look = [
        s.display, s.position, s.filter, s.margin, s.padding, s.borderTopWidth, s.borderTopStyle, s.borderTopColor,
        s.backgroundColor, s.color, s.opacity, s.pointerEvents, s.userSelect, s.gap, s.cursor, s.zIndex,
      ]
      return `${selector}: ${look.join(' | ')} | backdrop ${getComputedStyle(el, '::backdrop').backgroundColor}`
    }), probes)
    const both = await snapshot()
    await page.evaluate((list) => {
      for (const name of list) {
        for (const el of document.querySelectorAll(`.${name}`)) el.classList.remove(name)
      }
    }, classes)
    expect(await snapshot(), `${path} with the ${stripped} names stripped`).toEqual(both)
  }
}

const POST_TWINS = {
  legacy: [
    'sp-toggle', 'sp-wrap', 'sp-blur', 'sp-mosaic', 'sp-censored', 'sp-body', 'sp-btn', 'sp-btn-label', 'sp-rehide',
    'sp-redacted', 'sp-redacted-text', 'revealed', 'compare-before', 'compare-after', 'compare-label', 'compare-handle',
    'compare-handle-line', 'compare-handle-thumb', 'compare-play',
  ],
  standard: [
    'sakka-spoiler-toggle', 'sakka-spoiler-wrap', 'sakka-spoiler-body', 'sakka-spoiler-button',
    'sakka-spoiler-button-label', 'sakka-spoiler-rehide', 'sakka-spoiler-redacted', 'sakka-spoiler-redacted-text',
    'sakka-spoiler--blur', 'sakka-spoiler--mosaic', 'sakka-spoiler--censored', 'sakka-spoiler--redacted',
    'sakka-compare-before', 'sakka-compare-after', 'sakka-compare-label', 'sakka-compare-handle',
    'sakka-compare-handle-line', 'sakka-compare-handle-thumb', 'sakka-compare-play', 'sakka-figure',
  ],
}
// Located before any name is stripped, so a probe may use either set.
const POST_PROBES = [
  '.sakka-spoiler-toggle', '.sakka-spoiler-wrap', '.sakka-spoiler--blur .sakka-spoiler-wrap > div',
  '.sakka-spoiler--blur .sakka-spoiler-body', '.sakka-spoiler--mosaic .sakka-spoiler-body',
  '.sakka-spoiler--censored .sakka-spoiler-body', '.sakka-spoiler--blur .sakka-spoiler-button',
  '.sakka-spoiler--blur .sakka-spoiler-button-label', '.sakka-spoiler--censored .sakka-spoiler-button-label',
  '.sp-btn-dark', '.sp-btn-dark .sakka-spoiler-button-label', '.sakka-spoiler-rehide', '.sakka-spoiler-redacted',
  '.sakka-spoiler-redacted-text', '.sakka-compare-before', '.sakka-compare-after', '.sakka-compare-label',
  '.sakka-compare-handle', '.sakka-compare-handle-line', '.sakka-compare-handle-thumb', '.sakka-compare-play',
]
const PAGE_TWINS = {
  legacy: ['page-gallery', 'page-video', 'page-video-open', 'page-video-dialog', 'page-video-close', 'page-tabs', 'page-buttons', 'page-button'],
  standard: [
    'sakka-gallery', 'sakka-gallery-item', 'sakka-video', 'sakka-video-open', 'sakka-video-link', 'sakka-video-dialog',
    'sakka-video-close', 'sakka-tabs', 'sakka-tabs-list', 'sakka-tabs-tab', 'sakka-tabs-panel', 'sakka-button-row',
    'sakka-button-row-button',
  ],
}
const PAGE_PROBES = [
  '.sakka-gallery', '.sakka-gallery-item', '.sakka-gallery img', '.sakka-gallery figcaption', '.sakka-video',
  '.sakka-video-open', '.sakka-tabs-list', '.sakka-tabs-tab', '.sakka-tabs-tab[aria-selected="true"]',
  '.sakka-tabs-panel', '.sakka-tabs-panel[hidden]', '.sakka-button-row', '.sakka-button-row-button',
]

const HEADER_TWINS = {
  legacy: ['space-header', 'space-header-desc', 'cat-nav', 'space-subnav'],
  standard: ['sakka-space-header', 'sakka-space-header-title', 'sakka-space-header-desc', 'sakka-space-header-subnav'],
}
const HEADER_PROBES = [
  '.sakka-space-header', '.sakka-space-header-title', '.sakka-space-header-desc', '.sakka-space-header-subnav',
  '.sakka-space-header-subnav a',
]
const PAGINATION_TWINS = {
  legacy: ['pagination', 'pagination-info', 'pagination-prev', 'pagination-next'],
  standard: ['sakka-pagination', 'sakka-pagination-info', 'sakka-pagination-prev', 'sakka-pagination-next'],
}
const DIRECTORY_TWINS = {
  legacy: ['dir-page', 'dir-header', 'dir-count', 'dir-search'],
  standard: ['sakka-directory', 'sakka-directory-header', 'sakka-directory-count', 'sakka-directory-search'],
}
const DIRECTORY_PROBES = [
  '.sakka-directory', '.sakka-directory-header', '.sakka-directory-header h1', '.sakka-directory-header h1 svg',
  '.sakka-directory-count', '.sakka-directory-search',
]

test('standard_selectors_match_their_legacy_twins', async ({ page }) => {
  await checkTwins(page, `/blogs/example/general/${COMPONENT_POST}/`, POST_TWINS, POST_PROBES)
  await checkTwins(page, `/blogs/${COMPONENTS_SPACE}/`, PAGE_TWINS, PAGE_PROBES)
  await checkTwins(page, `/blogs/${INDEX_SPACE}/`, HEADER_TWINS, HEADER_PROBES)
  await checkTwins(page, `/blogs/${INDEX_SPACE}/general/`, PAGINATION_TWINS, ['.sakka-pagination', '.sakka-pagination-info', '.sakka-pagination-next'])
  await checkTwins(page, `/blogs/${INDEX_SPACE}/general/page/2/`, PAGINATION_TWINS, ['.sakka-pagination-prev'])
  await checkTwins(page, '/blogs/', DIRECTORY_TWINS, DIRECTORY_PROBES)
})

test('standard_selectors_match_their_legacy_twins_in_each_state', async ({ page }) => {
  await checkTwins(page, `/blogs/example/general/${COMPONENT_POST}/`, POST_TWINS, POST_PROBES, async () => {
    await page.evaluate(() => {
      for (const toggle of document.querySelectorAll<HTMLInputElement>('.sakka-spoiler-toggle')) toggle.checked = true
      document.querySelector<HTMLElement>('.sakka-spoiler-redacted')!.click()
      document.querySelector<HTMLElement>('.sakka-compare-play')!.click()
    })
    await expect(page.locator('.sakka-compare-play.is-playing')).toBeAttached()
  })
  await checkTwins(page, `/blogs/${COMPONENTS_SPACE}/`, PAGE_TWINS, [
    ...PAGE_PROBES, '.sakka-video-dialog', '.sakka-video-close',
  ], async () => {
    await page.locator('.sakka-video-open').click()
    await expect(page.locator('.sakka-video-dialog')).toBeVisible()
  })
})

test('section_css_sizes_the_prose_inside_it', async ({ page }) => {
  await page.goto(`/blogs/${PROSE_SPACE}/`, { waitUntil: 'load' })
  const size = (el: Element) => getComputedStyle(el).fontSize
  expect(await page.locator('[data-page-section="sized"]').evaluate(size)).toBe('32px')
  expect(await page.locator('[data-page-section="sized"] .page-prose').evaluate(size)).toBe('32px')
  expect(await page.locator('[data-page-section="sized"] .page-prose p').evaluate(size)).toBe('32px')
})

test('links_block_icon_keeps_its_size', async ({ page, request }) => {
  test.setTimeout(240_000)
  await page.route(`**${TALL_ICON}`, (route) => route.fulfill({
    contentType: 'image/svg+xml',
    body: '<svg xmlns="http://www.w3.org/2000/svg" width="10" height="30"><rect width="10" height="30"/></svg>',
  }))
  const check = async () => {
    await page.goto(`/${PLAIN_PAGE}/`, { waitUntil: 'load' })
    const icon = page.locator('.contacts-icon')
    await expect.poll(() => icon.evaluate((el: HTMLImageElement) => el.naturalHeight)).toBeGreaterThan(0)
    expect(await icon.evaluate((el) => getComputedStyle(el).height)).toBe('20px')
  }
  await check()
  await inEachSkin(request, check)
})

test('reader_text_size_only_changes_posts', async ({ page }) => {
  const size = (el: Element) => getComputedStyle(el).fontSize
  const sizes = async () => {
    const out: Record<string, string> = {}
    for (const path of [`/blogs/${PROSE_SPACE}/`, `/${PLAIN_PAGE}/`]) {
      await page.goto(path, { waitUntil: 'load' })
      out[path] = await page.locator('.sakka-prose p').first().evaluate(size)
    }
    await page.goto(`/blogs/example/general/${FULL_POST}/`, { waitUntil: 'load' })
    out.post = await page.locator('.post-body p').first().evaluate(size)
    return out
  }
  const { post: normalPost, ...normalPages } = await sizes()
  await page.evaluate(() => localStorage.setItem('reader-settings', JSON.stringify({ fontsize: 'large' })))
  const { post: largePost, ...largePages } = await sizes()
  expect(largePages).toEqual(normalPages)
  expect(largePost).not.toBe(normalPost)
})

test('reader_bar_stays_off_pages_with_prose', async ({ page }) => {
  for (const path of [`/blogs/${PROSE_SPACE}/`, `/${PLAIN_PAGE}/`]) {
    await page.goto(path, { waitUntil: 'load' })
    await expect(page.locator('.sakka-prose').first(), path).toBeAttached()
    await expect(page.locator('.sakka-bar').first(), path).toBeAttached()
    await expect(page.locator('.sakka-bar--reader'), path).toHaveCount(0)
  }
  await page.goto(`/blogs/example/general/${FULL_POST}/`, { waitUntil: 'load' })
  await expect(page.locator('.sakka-bar--reader')).toBeAttached()
})

test('hero_scroll_cue_target_exists', async ({ page }) => {
  await page.goto(`/blogs/${FOCUS_HERO}/`, { waitUntil: 'load' })
  const targets = await page.locator('.hero-scroll-cue').evaluateAll((cues: HTMLAnchorElement[]) =>
    cues.map((cue) => ({ hash: cue.hash, found: document.querySelectorAll(cue.hash).length })))
  expect(targets).toHaveLength(2)
  expect(targets.map((t) => t.found)).toEqual([1, 1])
  expect(targets[0]!.hash).not.toBe(targets[1]!.hash)
})

test('hero_scroll_cue_has_a_background', async ({ page }) => {
  await page.goto(`/blogs/${FOCUS_HERO}/`, { waitUntil: 'load' })
  const background = () => page.locator('.hero-scroll-cue').first().evaluate((el) => getComputedStyle(el).backgroundColor)
  expect(await background()).not.toBe('rgba(0, 0, 0, 0)')
  await page.addStyleTag({ content: ':root { --surface: rgb(9, 8, 7) }' })
  await expect.poll(background).toBe('rgb(9, 8, 7)')
})

test('hero_scroll_cue_target_is_below_the_cue', async ({ page }) => {
  await page.goto(`/blogs/${FOCUS_HERO}/`, { waitUntil: 'load' })
  const below = await page.locator('.hero-scroll-cue').first().evaluate((el: HTMLAnchorElement) => {
    const target = document.querySelector(el.hash)!
    return target.getBoundingClientRect().top >= el.getBoundingClientRect().top
  })
  expect(below).toBe(true)
})

test('hero_scroll_cue_scrolls_past_the_hero', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 200 })
  await page.goto(`/blogs/${FOCUS_HERO}/`, { waitUntil: 'load' })
  const cue = page.locator('.hero-scroll-cue').first()
  await cue.scrollIntoViewIfNeeded()
  const before = await page.evaluate(() => window.scrollY)
  await cue.click()
  await expect.poll(() => page.evaluate(() => window.scrollY)).toBeGreaterThan(before)
  const heroBottom = await page.locator('.sakka-hero').first().evaluate((el) => el.getBoundingClientRect().bottom)
  expect(Math.abs(heroBottom)).toBeLessThanOrEqual(4)
})

test('the current carousel dot has aria-current and the current look', async ({ page }) => {
  // No transitions: the slide change finishes at once, and it would otherwise
  // put the legacy class back when it ends.
  await page.emulateMedia({ reducedMotion: 'reduce' })
  await page.goto(`/blogs/example/general/${CAROUSEL_POST}/`, { waitUntil: 'load' })
  const dots = page.locator('.sakka-carousel-dot')
  await expect(dots.first()).toHaveAttribute('aria-current', 'true')
  await expect(dots.nth(1)).toHaveAttribute('aria-current', 'false')
  const look = (el: Element) => {
    const s = getComputedStyle(el)
    return { opacity: s.opacity, background: s.backgroundColor }
  }
  const current = await dots.first().evaluate(look)
  await page.locator('.sakka-carousel-next').click()
  await expect(dots.nth(1)).toHaveAttribute('aria-current', 'true')
  await page.mouse.move(0, 0)
  await expect.poll(() => dots.nth(1).evaluate(look)).toEqual(current)
  expect(current.opacity).toBe('1')

  // The script also toggles the legacy class, which carries the same look.
  // Without it, only the aria-current selectors can give the look.
  await dots.nth(1).evaluate((el) => el.classList.remove('carousel-dot-active'))
  expect(await dots.nth(1).evaluate(look)).toEqual(current)

  // The seeded post has no thumbnails: a thumbnail is a dot with one more class.
  const border = (el: Element) => getComputedStyle(el).borderTopColor
  for (const dot of [dots.first(), dots.nth(1)]) {
    await dot.evaluate((el) => el.classList.add('sakka-carousel-thumbnail'))
  }
  expect(await dots.nth(1).evaluate(border)).toBe(current.background)
  expect(await dots.first().evaluate(border)).toBe('rgba(0, 0, 0, 0)')
})

test('the menu toggle opens the site header links on a narrow screen', async ({ page }) => {
  await page.setViewportSize({ width: 375, height: 800 })
  await page.goto('/', { waitUntil: 'load' })
  const links = page.locator('.sakka-site-header-links')
  const toggle = page.locator('.sakka-site-header-menu-toggle')
  await expect(links).toBeHidden()
  await toggle.click()
  await expect(toggle).toHaveAttribute('aria-expanded', 'true')
  await expect(links).toBeVisible()
  await toggle.click()
  await expect(links).toBeHidden()
})

test.describe('A header with the logo on the right', () => {
  const LOGO = { 'header.logo_url': 'logo.png', 'header.logo_position': 'right' }
  const NO_LOGO = { 'header.logo_url': '', 'header.logo_position': '' }

  test.afterAll(async ({ request }) => {
    await finishSave(request, await request.patch('/api/settings/instance', { data: NO_LOGO }))
  })

  test('logo_right_reverses_the_title', async ({ page, request }) => {
    await finishSave(request, await request.patch('/api/settings/instance', { data: LOGO }))
    await page.goto(`/?_cb=${Date.now()}`, { waitUntil: 'load' })
    const header = page.locator('.sakka-site-header')
    await expect(header).toHaveClass(/sakka-site-header--logo-right/)
    const title = page.locator('.sakka-site-header-title')
    await expect(title).toHaveClass(/site-title--logo-right/)
    await expect(title.locator('.sakka-site-header-logo')).toBeAttached()
    expect(await title.evaluate((el) => {
      const s = getComputedStyle(el)
      return `${s.display} ${s.flexDirection}`
    })).toBe('flex row-reverse')
  })
})
