import { expect, type Page } from '@playwright/test'

/**
 * Helper: interact with a SearchSelect component.
 * Finds the trigger by its displayed text (placeholder or current value),
 * opens it, types to filter, then clicks the matching option.
 */
export async function pickSearchSelect(page: Page, triggerText: string, optionText: string) {
  const trigger = page.locator('button[aria-haspopup="listbox"]', { hasText: triggerText }).first()
  await trigger.click()

  await expect(trigger).toHaveAttribute('aria-controls', /^\S+$/)
  const listboxId = JSON.stringify(await trigger.getAttribute('aria-controls'))
  const search = page.getByRole('combobox').and(page.locator(`[aria-controls=${listboxId}]`))
  await search.fill(optionText)

  const listbox = page.getByRole('listbox').and(page.locator(`[id=${listboxId}]`))
  await listbox.getByRole('option', { name: optionText, exact: true }).click()
}
