// Badge and chip text keeps 4.5:1 on its fill in normal contrast and 7:1 in high contrast, in light and dark mode, as
// the browser draws it. The palette tests check the colour tokens; this checks the colours the components pick, which
// include the named colour badges and chips drawn outside the Badge component.
import { dirname, join } from 'node:path'
import type { Locator, Page } from '@playwright/test'
import { test, expect, runSqlite, workerServer } from './fixtures'
import { apiFetch, purgePost, seedConnectionLog, seedFirewallRules, seedHoneypotHits } from './_helpers'
import { ADMIN_THEMES, drawnText, requiredContrast, saveAdminTheme, themeName, type AdminTheme } from './support/contrast'

const ALLOW_IP = '198.51.100.71'
const BLOCK_IP = '198.51.100.72'
const FIREWALL_LOG_IP = '198.51.100.73'
const HONEYPOT_IP = '198.51.100.74'
const POSTS = [
  { slug: 'contrast-draft', title: 'Contrast draft', settings: { draft: true } },
  { slug: 'contrast-published', title: 'Contrast published', settings: { draft: false } },
  { slug: 'contrast-scheduled', title: 'Contrast scheduled', settings: { draft: false, publish_at: '2099-01-01T00:00:00Z' } },
  { slug: 'contrast-private', title: 'Contrast private', settings: { draft: false, visibility: 'private' } },
  { slug: 'contrast-unlisted', title: 'Contrast unlisted', settings: { draft: false, visibility: 'unlisted' } },
]

/** Every Badge component; its root carries the class `badge--<variant>`. */
const BADGES = '[class*="badge--"]'

type Measure = (elements: Locator, opts?: { mayBeEmpty?: boolean; where?: string }) => Promise<void>

async function open(page: Page, path: string, theme: AdminTheme) {
  await page.goto(path)
  const html = page.locator('html')
  await expect(html).toHaveAttribute('data-admin-theme', theme.mode)
  if (theme.contrast === 'high') await expect(html).toHaveAttribute('data-contrast', 'high')
  else await expect(html).not.toHaveAttribute('data-contrast', /.*/)
}

const SCREENS: { name: string; visit: (page: Page, theme: AdminTheme, measure: Measure) => Promise<void> }[] = [
  {
    name: 'Posts',
    async visit(page, theme, measure) {
      await open(page, '/_kanri/posts', theme)
      await expect(page.getByRole('link', { name: 'Contrast unlisted' })).toBeVisible({ timeout: 10_000 })
      for (const variant of ['published', 'draft', 'scheduled', 'private', 'unlisted']) {
        await expect(page.locator(`.badge--${variant}`).first()).toBeVisible()
      }
      await measure(page.locator(BADGES))
      // A hovered, selected or editing row is drawn in the accent tint.
      for (const post of POSTS) {
        const row = page.locator('.post-row', { hasText: post.title })
        await row.hover()
        await measure(row.locator(BADGES), { where: 'hovered row' })
      }
      const tag = page.locator('td button.post-tag', { hasText: 'intro' }).first()
      await tag.click()
      await expect(tag).toHaveAttribute('aria-pressed', 'true')
      await measure(tag)
    },
  },
  {
    name: 'Firewall rules',
    async visit(page, theme, measure) {
      await open(page, '/_kanri/admin/firewall/rules', theme)
      await expect(page.getByText(ALLOW_IP)).toBeVisible({ timeout: 10_000 })
      await expect(page.getByText(BLOCK_IP)).toBeVisible()
      await measure(page.locator(BADGES))
    },
  },
  {
    name: 'Firewall',
    async visit(page, theme, measure) {
      await open(page, '/_kanri/admin/firewall', theme)
      await expect(page.getByRole('heading', { level: 1 }).first()).toBeVisible({ timeout: 10_000 })
      await measure(page.locator(BADGES), { mayBeEmpty: true })
    },
  },
  {
    name: 'Users',
    async visit(page, theme, measure) {
      await open(page, '/_kanri/admin/users', theme)
      await expect(page.getByText('e2e_admin').first()).toBeVisible({ timeout: 10_000 })
      await measure(page.locator(BADGES))
    },
  },
  {
    name: 'Logs',
    async visit(page, theme, measure) {
      await open(page, '/_kanri/admin/logs', theme)
      await expect(page.locator('[data-row-key]').filter({ hasText: HONEYPOT_IP })).toBeVisible({ timeout: 15_000 })
      await expect(page.locator('[data-row-key]').filter({ hasText: FIREWALL_LOG_IP })).toBeVisible()
      await measure(page.locator(BADGES))
    },
  },
  {
    name: 'Profile',
    async visit(page, theme, measure) {
      await open(page, '/_kanri/profile', theme)
      await expect(page.locator(BADGES).first()).toBeVisible({ timeout: 10_000 })
      await measure(page.locator(BADGES))
    },
  },
  {
    name: 'Space settings',
    async visit(page, theme, measure) {
      await open(page, '/_kanri/s/example/settings', theme)
      await expect(page.locator(BADGES).first()).toBeVisible({ timeout: 10_000 })
      await measure(page.locator(BADGES))
    },
  },
  {
    name: 'Themes',
    async visit(page, theme, measure) {
      await open(page, '/_kanri/admin/themes', theme)
      await expect(page.getByText('vanilla-base').first()).toBeVisible({ timeout: 10_000 })
      await measure(page.locator(`${BADGES}, .badge-builtin`))
    },
  },
]

test.beforeAll(async () => {
  for (const post of POSTS) {
    await purgePost(post.slug)
    const created = await apiFetch('/spaces/example/general/posts', {
      method: 'POST',
      body: JSON.stringify({ slug: post.slug, title: post.title, body: `= ${post.title}\n\nContrast check.\n`, ...post.settings }),
    })
    if (!created.ok) throw new Error(`creating ${post.slug} failed: ${created.status} ${await created.text()}`)
  }
  seedFirewallRules([
    { ip: ALLOW_IP, verdict: 'allow', note: 'e2e contrast check' },
    { ip: BLOCK_IP, verdict: 'block', note: 'e2e contrast check' },
  ])
  seedConnectionLog([{ ip: FIREWALL_LOG_IP, reason: 'reputation', score: 92, provider: 'e2e-test-provider', country: 'DE' }])
  seedHoneypotHits([{ ip: HONEYPOT_IP, user_agent: 'e2e-contrast-bot/1.0' }])
})

test.afterAll(async () => {
  for (const post of POSTS) await purgePost(post.slug)
  const firewall = join(dirname(workerServer().dbPath), 'firewall.sqlite')
  runSqlite(firewall, `DELETE FROM allowlist WHERE ip = '${ALLOW_IP}'; DELETE FROM blocklist WHERE ip = '${BLOCK_IP}';
    DELETE FROM connection_log WHERE ip = '${FIREWALL_LOG_IP}';`)
  runSqlite(workerServer().dbPath, `DELETE FROM honeypot_hits WHERE ip = '${HONEYPOT_IP}';`)
})

test.afterEach(async ({ request }) => {
  await saveAdminTheme(request, null)
})

for (const theme of ADMIN_THEMES) {
  test(`badge and chip text keeps ${requiredContrast(theme)}:1 in ${themeName(theme)}`, async ({ page, request }) => {
    test.setTimeout(180_000)
    await saveAdminTheme(request, theme)
    const failures: string[] = []
    for (const screen of SCREENS) {
      const measure: Measure = async (elements, opts = {}) => {
        const found = await elements.all()
        const where = opts.where ? `${screen.name}, ${opts.where}` : screen.name
        if (found.length === 0 && !opts.mayBeEmpty) failures.push(`${where}: no badge or chip found`)
        for (const element of found) {
          if (!await element.isVisible()) continue
          const drawn = await drawnText(element)
          if (drawn.ratio < requiredContrast(theme)) {
            const label = (await element.innerText()).trim()
            failures.push(`${where}: "${label}" ${drawn.text} on ${drawn.fill} is ${drawn.ratio.toFixed(2)}:1`)
          }
        }
      }
      await screen.visit(page, theme, measure)
    }
    expect(failures).toEqual([])
  })
}
