import { test, expect, type Page } from '@playwright/test'
import { startFixtureServer } from './support/visual-writing'
const output = process.env.SAKKA_MANAGED_EDITOR_FIXTURE ?? ''
test.skip(!output, 'Build the gateway fixture (e2e/gateway-leave.vite.config.ts) and set SAKKA_MANAGED_EDITOR_FIXTURE to run this proof.')
let server: Awaited<ReturnType<typeof startFixtureServer>>, baseURL: string
test.use({ channel: 'chromium' })
test.beforeAll(async () => { server = await startFixtureServer(output); baseURL = server.baseURL })
test.afterAll(async () => { await server.close() })

type Gateway = { answer(...values: boolean[]): void; mounts(): number; push(path: string): Promise<string | null>; logout(): Promise<boolean[]>; path(): string }
const gateway = <T>(page: Page, run: (gateway: Gateway) => T | Promise<T>) => page.evaluate(`(${run.toString()})(window.gateway)`) as Promise<T>
const saved = '/write/blog/journal/a-story'
const position = (page: Page) => page.evaluate(() => (history.state as { position: number }).position)
/** Opens Home, then a new post on top of it, and returns the new post's history position. */
async function openNewPost(page: Page) {
  await page.goto(`${baseURL}/gateway-leave.html`)
  await expect(page.getByText('Home')).toBeVisible()
  await gateway(page, gateway => { void gateway.push('/write/blog/journal') })
  await expect(page.locator('.editor')).toBeVisible()
  await expect.poll(() => page.evaluate(() => location.search)).toMatch(/^\?draft=/)
  return position(page)
}
/** The page stays on the saved post, at the given history position, in its first editor. */
async function staysOnSavedPost(page: Page, at: number) {
  await expect.poll(() => page.evaluate(() => location.pathname)).toBe(saved)
  // A reverted traversal or a second leave check would land after the address change.
  await page.waitForTimeout(500)
  expect(await page.evaluate(() => location.pathname)).toBe(saved)
  expect(await gateway(page, gateway => gateway.path())).toBe(saved)
  expect(await position(page)).toBe(at)
  expect(await gateway(page, gateway => gateway.mounts())).toBe(1)
  await page.evaluate(() => history.back())
  await expect.poll(() => page.evaluate(() => location.pathname)).toBe('/home')
  await expect.poll(() => gateway(page, gateway => gateway.path())).toBe('/home')
}

test('staying after Back keeps the saved address on the same history entry', async ({ page }) => {
  const at = await openNewPost(page)
  await gateway(page, gateway => gateway.answer(false))
  await page.evaluate(() => history.back())
  await staysOnSavedPost(page, at)
})

test('staying after a link keeps the saved address on the same history entry', async ({ page }) => {
  const at = await openNewPost(page)
  await gateway(page, gateway => gateway.answer(false))
  await gateway(page, gateway => { void gateway.push('/home') })
  await staysOnSavedPost(page, at)
})

test('staying at sign-out moves to the saved address without waiting for a navigation', async ({ page }) => {
  const at = await openNewPost(page)
  await gateway(page, gateway => gateway.answer(false))
  expect(await gateway(page, gateway => gateway.logout())).toEqual([false])
  await staysOnSavedPost(page, at)
})

test('leaving after Back drops the saved address', async ({ page }) => {
  await openNewPost(page)
  await page.evaluate(() => history.back())
  await expect.poll(() => gateway(page, gateway => gateway.path())).toBe('/home')
  await page.waitForTimeout(500)
  expect(await page.evaluate(() => location.pathname)).toBe('/home')
  await page.evaluate(() => history.forward())
  await expect.poll(() => page.evaluate(() => location.pathname)).toBe('/write/blog/journal')
})
