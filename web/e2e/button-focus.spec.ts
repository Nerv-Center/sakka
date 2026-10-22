import { test, expect, type Locator, type Page } from './fixtures'
import { tokenColour } from './_helpers'

/** Press Tab until `target` has focus, the way a keyboard user reaches it. */
async function tabTo(page: Page, target: Locator) {
  for (let presses = 0; presses < 100; presses++) {
    if (await target.evaluate(el => el === document.activeElement)) return
    await page.keyboard.press('Tab')
  }
  throw new Error(`Tab never reached ${target}`)
}

/** The outline and shadow a control draws while it has focus. */
function focusStyle(control: Locator) {
  return control.evaluate(el => {
    const style = getComputedStyle(el)
    return { outline: `${style.outlineStyle} ${style.outlineWidth} ${style.outlineColor}`, shadow: style.boxShadow }
  })
}

for (const colorScheme of ['light', 'dark'] as const) {
  test(`admin buttons show the focus ring when reached with Tab in ${colorScheme}`, async ({ page }) => {
    await page.emulateMedia({ colorScheme })
    await page.goto('/_kanri/admin/users')
    const ring = `solid 2px ${await tokenColour(page, '--admin-accent')}`

    // An IconButton in the admin's row.
    const reset = page.getByRole('button', { name: 'Reset password', exact: true }).first()
    await tabTo(page, reset)
    expect((await focusStyle(reset)).outline, 'Reset password icon').toBe(ring)

    // Its dialog has a btn-secondary and a btn-primary.
    await page.keyboard.press('Enter')
    const dialog = page.getByRole('dialog')
    for (const name of ['Cancel', 'Reset password']) {
      const button = dialog.getByRole('button', { name, exact: true })
      await tabTo(page, button)
      expect((await focusStyle(button)).outline, `dialog ${name}`).toBe(ring)
    }
  })
}

test('the Pages list delete button draws the focus ring once', async ({ page }) => {
  const slug = 'e2e-focus-ring'
  await page.request.delete(`/api/admin/pages/${slug}`).catch(() => {})
  const created = await page.request.post('/api/admin/pages', { data: { slug, title: 'Focus ring', template: 'blank-block' } })
  expect(created.ok()).toBe(true)
  try {
    await page.goto('/_kanri/admin/pages')
    const remove = page.getByRole('button', { name: 'Delete page: Focus ring', exact: true })
    await tabTo(page, remove)
    // The outline, with no second ring drawn as a shadow around it.
    expect(await focusStyle(remove)).toEqual({ outline: `solid 2px ${await tokenColour(page, '--admin-accent')}`, shadow: 'none' })
  } finally {
    await page.request.delete(`/api/admin/pages/${slug}`)
  }
})
