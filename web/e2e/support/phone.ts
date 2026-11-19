import { expect, type Page } from '@playwright/test'

/** The phone the layout checks run at. */
export const PHONE = { width: 390, height: 844 }
/** The smallest box a finger can hit reliably. */
const TAP_SIZE = 44

/** A control that is too small to tap or reaches past the screen's left or right edge. */
export type PhoneProblem = { name: string; width: number; height: number; left: number; right: number }
export type PhoneReport = { scrollWidth: number; problems: PhoneProblem[] }

/**
 * Measures the page at phone width. The controls checked are those in the open dialog, or in
 * `pageRoot` when no dialog is open. Only the horizontal position is checked, because pages scroll.
 */
export async function measurePhone(page: Page, pageRoot: string): Promise<PhoneReport> {
  return page.evaluate(({ pageRoot, width, tapSize }) => {
    const visible = (element: Element) => {
      const box = element.getBoundingClientRect()
      return box.width > 0 && box.height > 0 && element.checkVisibility({ visibilityProperty: true })
    }
    const dialogs = [...document.querySelectorAll('dialog[open], [role="dialog"]')].filter(visible)
    const root = dialogs.at(-1) ?? document.querySelector(pageRoot)
    if (!root) throw new Error(`Nothing on the page matches ${pageRoot}`)
    const name = (element: Element) => {
      const labelledBy = element.getAttribute('aria-labelledby')?.split(/\s+/).map(id => document.getElementById(id)?.textContent ?? '').join(' ')
      const labels = element instanceof HTMLInputElement || element instanceof HTMLSelectElement ? [...element.labels ?? []].map(label => label.textContent ?? '').join(' ') : ''
      const text = element instanceof HTMLElement && !(element instanceof HTMLSelectElement) ? element.innerText : ''
      const found = element.getAttribute('aria-label') || labelledBy || labels || text || element.getAttribute('title') || element.getAttribute('placeholder') || ''
      return `${element.tagName.toLowerCase()} "${found.replace(/\s+/g, ' ').trim()}"`
    }
    const controls = root.querySelectorAll('button, select, [role="button"], input:not([type="checkbox"]):not([type="radio"]):not([type="range"]):not([type="hidden"])')
    const problems = [...controls].filter(control => !control.matches('[role="switch"]') && visible(control)).flatMap(control => {
      const box = control.getBoundingClientRect()
      const round = (value: number) => Math.round(value * 10) / 10
      if (box.height >= tapSize && box.left >= 0 && box.right <= width) return []
      return [{ name: name(control), width: round(box.width), height: round(box.height), left: round(box.left), right: round(box.right) }]
    })
    return { scrollWidth: document.documentElement.scrollWidth, problems }
  }, { pageRoot, width: PHONE.width, tapSize: TAP_SIZE })
}

/** Fails, naming each control, when the page scrolls sideways or a control is too small or off screen. */
export async function expectFitsPhone(page: Page, pageRoot: string) {
  const report = await measurePhone(page, pageRoot)
  expect.soft(report.scrollWidth, 'the page scrolls sideways').toBeLessThanOrEqual(PHONE.width)
  expect.soft(report.problems, `controls under ${TAP_SIZE} px tall or outside the screen`).toEqual([])
}
