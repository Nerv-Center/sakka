import { test, expect } from './fixtures'

// EditorDialog stops keydown from leaving it, so page-level shortcuts stay
// quiet while it is open; Escape still closes it through the native dialog.
test('the card style dialog closes on Escape and keeps Ctrl+K to itself', async ({ page }) => {
  await page.goto('/_kanri/admin/portal')
  await page.getByRole('button', { name: 'Add section', exact: true }).click()
  await page.getByRole('dialog', { name: 'Add section', exact: true }).getByTestId('portal-add-spaces').click()
  const trigger = page.getByTestId('portal-section-row').last().getByTestId('card-style-trigger')
  await trigger.click()

  const dialog = page.getByRole('dialog', { name: 'Card style' })
  await expect(dialog).toBeVisible()
  await page.keyboard.press('Control+k')
  await expect(page.getByRole('dialog')).toHaveCount(1)
  await expect(dialog).toBeVisible()

  await page.keyboard.press('Escape')
  await expect(dialog).toHaveCount(0)
  await expect(trigger).toBeFocused()
})
