import { expect, type Page } from '@playwright/test'

/**
 * Helper: interact with a SearchSelect component.
 * Finds the trigger by its displayed text (placeholder or current value),
 * opens it, types to filter, then clicks the matching option.
 */
export async function pickSearchSelect(page: Page, triggerText: string, optionText: string) {
  const trigger = page.locator('button', { hasText: triggerText }).first()
  const wrapper = trigger.locator('..')
  await trigger.click()

  // The SearchSelect dropdown opens inside the same wrapper as the trigger
  const searchInput = wrapper.locator('input[placeholder="Search..."]')
  await expect(searchInput).toBeVisible({ timeout: 3000 })
  await searchInput.fill(optionText)

  const option = wrapper.locator('.max-h-48 > div').filter({ hasText: optionText }).first()
  await option.click()
}
