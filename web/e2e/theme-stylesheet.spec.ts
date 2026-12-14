import type { APIResponse } from '@playwright/test'
import { test, expect, type APIRequestContext } from './fixtures'
import { finishBuildId } from './_build'

// Unassigned themes stay out of the public build. The editor gets their
// stylesheets through a short-lived token scoped to the requested theme.

const CREATED = 'e2e-stylesheet-new'
const IMPORTED = 'e2e-stylesheet-imported'

async function finishThemeBuild(request: APIRequestContext, response: APIResponse) {
  expect(response.ok()).toBe(true)
  const { build_id: buildId } = await response.json() as { build_id?: string }
  expect(buildId).toBeTruthy()
  expect((await finishBuildId(request, buildId!)).status).toBe('succeeded')
}

async function expectPreviewStylesheet(request: APIRequestContext, visitor: APIRequestContext, theme: string) {
  const publicPath = `/static/themes/${theme}/style.css`
  expect((await visitor.get(publicPath)).status()).toBe(404)

  const preview = await request.post('/api/preview/html', {
    data: { theme, html: `<html><head><link href="${publicPath}" rel="stylesheet"></head><body>Preview</body></html>` },
  })
  expect(preview.ok(), await preview.text()).toBe(true)
  const { token } = await preview.json() as { token: string }
  expect(token).toEqual(expect.any(String))
  expect(token.length).toBeGreaterThan(0)
  const previewPath = `/api/preview/assets/${encodeURIComponent(token)}/${theme}/style.css`
  const html = await visitor.get(`/api/preview/html/${encodeURIComponent(token)}`)
  expect(html.status()).toBe(200)
  expect(await html.text()).toContain(previewPath)
  const stylesheet = await visitor.get(previewPath)
  expect(stylesheet.status()).toBe(200)
  expect(stylesheet.headers()['content-type']).toContain('text/css')
}

test.describe('Theme stylesheets', () => {
  test.afterAll(async ({ request }) => {
    for (const slug of [CREATED, IMPORTED]) await request.delete(`/api/themes/${slug}`)
  })

  test('new and imported themes expose stylesheets only through preview tokens', async ({ request, playwright, perWorkerServer }) => {
    const visitor = await playwright.request.newContext({
      baseURL: perWorkerServer.baseURL,
      storageState: { cookies: [], origins: [] },
    })
    try {
      const created = await request.post('/api/themes', { data: { name: CREATED, from: 'vanilla-base' } })
      await finishThemeBuild(request, created)
      await expectPreviewStylesheet(request, visitor, CREATED)

      const exported = await request.post(`/api/themes/${CREATED}/export`)
      expect(exported.ok()).toBe(true)
      const imported = await request.post('/api/themes/import', {
        multipart: {
          file: { name: `${IMPORTED}.zip`, mimeType: 'application/zip', buffer: await exported.body() },
        },
      })
      await finishThemeBuild(request, imported)
      await expectPreviewStylesheet(request, visitor, IMPORTED)
    } finally {
      await visitor.dispose()
    }
  })
})
