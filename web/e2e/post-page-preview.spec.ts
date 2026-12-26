import { test, expect } from '@playwright/test'
import { createDocumentStore, startFixtureServer } from './support/visual-writing'
import { routePostPageApi } from './support/post-page'
const output = process.env.SAKKA_MANAGED_EDITOR_FIXTURE ?? ''
test.skip(!output, 'Build the recorded editor fixture and set SAKKA_MANAGED_EDITOR_FIXTURE to run this proof.')
let server: Awaited<ReturnType<typeof startFixtureServer>>, baseURL: string
test.use({ channel: 'chromium' })
test.beforeAll(async () => { server = await startFixtureServer(output); baseURL = server.baseURL })
test.afterAll(async () => { await server.close() })

test('the preview dialog shows the themed page', async ({ page }) => {
  await routePostPageApi(page, createDocumentStore())
  // Registered after the editor mocks, so these answer first.
  const previews: Record<string, unknown>[] = []
  let previewed!: () => void
  const firstPreview = new Promise<void>(resolve => { previewed = resolve })
  // The automatic save waits for the first preview, so that preview always goes to the new-draft route.
  await page.route('**/api/spaces/*/post-documents', async route => {
    if (route.request().method() === 'POST') await firstPreview
    await route.fallback()
  })
  await page.route('**/api/spaces/*/post-documents/preview', async route => {
    const payload = route.request().postDataJSON(); previews.push(payload); previewed()
    await route.fulfill({ json: { localRevision: payload.localRevision, dependencyKey: payload.dependencyKey, dependencyFingerprint: 'actual-fixture-context',
      html: '<!doctype html><p>Compiled article</p>', pageUrl: '/api/preview/html/t1', pageBusy: false, diagnostics: [] } })
  })
  await page.route('**/api/preview/html/t1', route => route.fulfill({ contentType: 'text/html', body: '<!doctype html><main>Themed article</main>' }))
  await page.goto(`${baseURL}/visual-writing-editor.html?new`)
  await expect(page.getByRole('textbox', { name: 'Document body' })).toBeEditable({ timeout: 15_000 })
  await page.getByRole('textbox', { name: 'Article title' }).fill('My trip')
  await page.getByRole('button', { name: 'Preview', exact: true }).click()
  const dialog = page.getByRole('dialog', { name: 'Article preview' })
  await expect(dialog.getByText('Preview up to date', { exact: true })).toBeVisible()
  expect(previews[0]).toMatchObject({ page: true, category: 'journal' })
  const frame = dialog.locator('iframe')
  await expect(frame).toHaveAttribute('src', '/api/preview/html/t1')
  await expect(frame).toHaveAttribute('sandbox', 'allow-scripts')
  await expect(dialog.frameLocator('iframe').getByText('Themed article')).toBeVisible()
})
