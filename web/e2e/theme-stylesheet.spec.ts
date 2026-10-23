import type { APIResponse } from '@playwright/test'
import { test, expect, type APIRequestContext } from './fixtures'
import { finishBuildId } from './_build'

// The theme editor previews a theme with its built stylesheet. Creating,
// duplicating or importing a theme starts the rebuild that publishes it and
// names that build in the response.

const CREATED = 'e2e-stylesheet-new'
const IMPORTED = 'e2e-stylesheet-imported'

async function finishThemeBuild(request: APIRequestContext, response: APIResponse) {
  expect(response.ok()).toBe(true)
  const { build_id: buildId } = await response.json() as { build_id?: string }
  expect(buildId).toBeTruthy()
  expect((await finishBuildId(request, buildId!)).status).toBe('succeeded')
}

test.describe('Theme stylesheets', () => {
  test.afterAll(async ({ request }) => {
    for (const slug of [CREATED, IMPORTED]) await request.delete(`/api/themes/${slug}`)
  })

  test('a new or imported theme has its stylesheet once its build finishes', async ({ request }) => {
    const created = await request.post('/api/themes', { data: { name: CREATED, from: 'vanilla-base' } })
    await finishThemeBuild(request, created)
    expect((await request.get(`/static/themes/${CREATED}/style.css`)).status()).toBe(200)

    const exported = await request.get(`/api/themes/${CREATED}/export`)
    expect(exported.ok()).toBe(true)
    const imported = await request.post('/api/themes/import', {
      multipart: {
        file: { name: `${IMPORTED}.zip`, mimeType: 'application/zip', buffer: await exported.body() },
      },
    })
    await finishThemeBuild(request, imported)
    expect((await request.get(`/static/themes/${IMPORTED}/style.css`)).status()).toBe(200)
  })
})
