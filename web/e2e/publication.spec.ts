import { rebuild, finishBuild } from './_build'
import { existsSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { test as base, expect, workerServer } from './fixtures'
import { deletePost } from './_helpers'
import { homePortalState } from './_portal'

// SQLite applies crawler settings to reader middleware on a 60-second poll.
// Wait for the observable anonymous response, including when DB already says
// Standard but a previous spec's Restrictive policy is still cached.
const test = base.extend<{ publicReader: void }>({
  publicReader: [async ({ request }, use) => {
    const settings = '/api/settings/instance'
    const snapshot = await request.get(settings)
    expect(snapshot.ok(), await snapshot.text()).toBe(true)
    const { values } = await snapshot.json() as { values: Record<string, unknown> }
    const policy = values['crawler.policy'] ?? 'standard'
    const changed = policy !== 'standard'
    try {
      if (changed) {
        const reset = await request.patch(settings, { data: { 'crawler.policy': 'standard' } })
        expect(reset.ok(), await reset.text()).toBe(true)
      }
      await expect.poll(async () => {
        const response = await readPublic('/')
        return { status: response.status, challenge: (await response.text()).includes('mamori_crawler_clearance=') }
      }, { timeout: 70_000, intervals: [1000, 2000, 5000] }).toEqual({ status: 200, challenge: false })
      await use()
    } finally {
      if (changed) {
        const restored = await request.patch(settings, { data: { 'crawler.policy': policy } })
        expect(restored.ok(), await restored.text()).toBe(true)
        const challenge = policy === 'restrictive' || policy === 'lockdown'
          || (policy === 'custom' && Boolean(values['crawler.honeypot'] || values['crawler.tarpit']))
        await expect.poll(async () => {
          const response = await readPublic('/')
          return { status: response.status, challenge: (await response.text()).includes('mamori_crawler_clearance=') }
        }, { timeout: 70_000, intervals: [1000, 2000, 5000] }).toEqual({ status: 200, challenge })
      }
    }
  }, { auto: true, timeout: 150_000 }],
})

const posts = '/api/spaces/example/general/posts'
const publicPath = (slug: string) => `/blogs/example/general/${slug}/`

// Use no admin cookie: assert the site an anonymous reader receives.
function readPublic(path: string) {
  return fetch(`${workerServer().baseURL}${path}`)
}

test('API build publishes public posts and excludes draft, private and scheduled posts', async ({ request }) => {
  const prefix = `publication-${Date.now()}`
  const cases = [
    { suffix: 'public', draft: false, visibility: 'public' },
    { suffix: 'draft', draft: true, visibility: 'public' },
    { suffix: 'private', draft: false, visibility: 'private' },
    { suffix: 'scheduled', draft: false, visibility: 'public', publish_at: '2099-01-01T00:00:00Z' },
  ]
  const created: string[] = []
  try {
    for (const item of cases) {
      const slug = `${prefix}-${item.suffix}`
      const result = await request.post(posts, { data: {
        slug, title: slug, body: `= ${slug}\n\nPublication visibility marker.`,
        draft: item.draft, visibility: item.visibility,
        ...('publish_at' in item ? { publish_at: item.publish_at } : {}),
      } })
      expect(result.ok(), await result.text()).toBe(true)
      created.push(slug)
    }
    await rebuild(request)
    const published = await readPublic(publicPath(`${prefix}-public`))
    expect(published.status).toBe(200)
    expect(await published.text()).toContain('Publication visibility marker.')
    for (const item of cases.slice(1)) {
      expect((await readPublic(publicPath(`${prefix}-${item.suffix}`))).status).toBe(404)
    }
    const home = await (await readPublic('/')).text()
    const space = await (await readPublic('/blogs/example/')).text()
    const category = await (await readPublic('/blogs/example/general/')).text()
    for (const item of cases.slice(1)) {
      for (const html of [home, space, category]) expect(html).not.toContain(`${prefix}-${item.suffix}`)
    }
  } finally {
    for (const slug of created) await deletePost(slug)
  }
})

test('failed API compilation retains the previously published public HTML', async ({ request }) => {
  const slug = `publication-retention-${Date.now()}`
  try {
    const created = await request.post(posts, { data: {
      slug, title: 'Publication retention', body: '= Published baseline\n\nPrevious complete HTML.',
      draft: false, visibility: 'public',
    } })
    expect(created.ok(), await created.text()).toBe(true)
    await rebuild(request)
    const beforePost = await readPublic(publicPath(slug))
    expect(beforePost.status).toBe(200)
    const postHtml = await beforePost.text()
    expect(postHtml).toContain('Previous complete HTML.')
    const homeHtml = await (await readPublic('/')).text()
    const edited = await request.put(`${posts}/${slug}`, { data: { body: '#unknown_function()' } })
    expect(edited.ok(), await edited.text()).toBe(true)
    const failed = await finishBuild(request, await request.post('/api/build'))
    expect(failed.status).toBe('failed')
    expect(failed.error).toBe('Build failed. Check the server logs.')
    expect(failed.result).toBeNull()
    const afterPost = await readPublic(publicPath(slug))
    expect(afterPost.status).toBe(200)
    expect(await afterPost.text()).toBe(postHtml)
    expect(await (await readPublic('/')).text()).toBe(homeHtml)
  } finally {
    await deletePost(slug)
  }
})

test('portal server preview returns retrievable HTML without publishing a legacy preview file', async ({ request }) => {
  const legacyPreview = join(dirname(workerServer().dbPath), 'public', '_home-preview.html')
  expect(existsSync(legacyPreview)).toBe(false)
  const before = await (await readPublic('/')).text()
  const { draft } = await homePortalState(request)
  const preview = await request.post('/api/admin/home/portal/preview', { data: { draft, test_scripts: false } })
  expect(preview.ok(), await preview.text()).toBe(true)
  const { token } = await preview.json() as { token: string }
  expect(token).toEqual(expect.any(String))
  expect(token.length).toBeGreaterThan(0)
  const rendered = await request.get(`/api/preview/html/${encodeURIComponent(token)}`)
  expect(rendered.status()).toBe(200)
  expect(rendered.headers()['content-type']).toContain('text/html')
  expect(rendered.headers()['cache-control']).toContain('no-store')
  expect(await rendered.text()).toContain('data-scope="homepage"')
  expect(existsSync(legacyPreview)).toBe(false)
  expect((await readPublic('/_home-preview.html')).status).toBe(404)
  expect(await (await readPublic('/')).text()).toBe(before)
})
