import { test, expect } from './fixtures'

// Adversarial proof of per-worker isolation. One test repeatedly rebuilds this
// worker's static site (regenerating its search-index.json); another reads the
// search index through the reader modal. Run at high workers with --repeat-each,
// builds and reads interleave heavily ACROSS workers — but each worker has its
// own server + site, so a rebuild can never corrupt another worker's read.
//
// On the shared-server config this exact pattern produces the rotating flakes
// (a build mid-read serves a half-built search index). Here it must not: every
// build and every read on a given server are sequenced within one worker, and
// no two workers share a server. Green at high concurrency = isolation works.
test.describe('isolation pilot', () => {
  test('builder: rebuild this worker\'s site', async ({ request }) => {
    const res = await request.post('/api/build')
    expect(res.ok()).toBeTruthy()
  })

  test('reader: search finds scaffold content', async ({ page }) => {
    await page.goto('/')
    await page.evaluate(() =>
      document.dispatchEvent(new KeyboardEvent('keydown', {
        key: 'k', code: 'KeyK', ctrlKey: true, bubbles: true, cancelable: true,
      })),
    )
    await page.locator('#search-input').fill('Hello')
    const result = page.locator('#search-results a').first()
    await expect(result).toBeVisible()
    await expect(result.locator('.search-title')).toContainText('Hello World')
  })
})
