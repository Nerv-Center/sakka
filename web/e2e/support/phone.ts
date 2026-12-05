import { expect, type Locator, type Page } from '@playwright/test'

/** The phone the layout checks run at. */
export const PHONE = { width: 390, height: 844 }
/** The smallest box a finger can hit reliably. */
const TAP_SIZE = 44

/** An element that is too small to tap or reaches past the screen's left or right edge. */
export type PhoneProblem = { name: string; width: number; height: number; left: number; right: number }
export type PhoneReport = { scrollWidth: number; problems: PhoneProblem[] }
/**
 * What to check: a selector for the page's root, whose controls are all checked unless a dialog is
 * open, or exact lists of locators. `tap` elements must be tappable and on screen; `bounds` elements
 * only on screen.
 */
export type PhoneTargets = string | { tap?: Locator[]; bounds?: Locator[] }
type Limits = { width: number; minHeight: number }

const CONTROLS = 'button, select, [role="button"], input:not([type="checkbox"]):not([type="radio"]):not([type="range"]):not([type="hidden"])'

/** Runs in the page: the visible elements that are shorter than `minHeight` or lie outside 0 to `width` px. */
function inspect(elements: Element[], { width, minHeight }: Limits): PhoneProblem[] {
  const name = (element: Element) => {
    const labelledBy = element.getAttribute('aria-labelledby')?.split(/\s+/).map(id => document.getElementById(id)?.textContent ?? '').join(' ')
    const labels = element instanceof HTMLInputElement || element instanceof HTMLSelectElement ? [...element.labels ?? []].map(label => label.textContent ?? '').join(' ') : ''
    const text = element instanceof HTMLElement && !(element instanceof HTMLSelectElement) ? element.innerText : ''
    const found = element.getAttribute('aria-label') || labelledBy || labels || text || element.getAttribute('title') || element.getAttribute('placeholder') || ''
    return `${element.tagName.toLowerCase()} "${found.replace(/\s+/g, ' ').trim()}"`
  }
  const round = (value: number) => Math.round(value * 10) / 10
  return elements.flatMap(element => {
    const box = element.getBoundingClientRect()
    if (box.width === 0 || box.height === 0 || !element.checkVisibility({ visibilityProperty: true })) return []
    // Layout sizes are whole 1/64 px units, but the rectangle is single precision: a 44 px row
    // placed at a fractional offset can measure 43.99997 px.
    const height = Math.round(box.height * 64) / 64
    if (height >= minHeight && box.left >= 0 && box.right <= width) return []
    return [{ name: name(element), width: round(box.width), height: round(box.height), left: round(box.left), right: round(box.right) }]
  })
}

/** The controls in the last visible open dialog, or in `pageRoot` when no dialog is open; switches are left out. */
async function rootControls(page: Page, pageRoot: string) {
  return page.evaluateHandle(({ pageRoot, controls }) => {
    const shown = (element: Element) => { const box = element.getBoundingClientRect(); return box.width > 0 && box.height > 0 && element.checkVisibility({ visibilityProperty: true }) }
    const root = [...document.querySelectorAll('dialog[open], [role="dialog"]')].filter(shown).at(-1) ?? document.querySelector(pageRoot)
    if (!root) throw new Error(`Nothing on the page matches ${pageRoot}`)
    return [...root.querySelectorAll(controls)].filter(control => !control.matches('[role="switch"]'))
  }, { pageRoot, controls: CONTROLS })
}

/** Measures the page at phone width. Only the horizontal position is checked, because pages scroll. */
export async function measurePhone(page: Page, targets: PhoneTargets): Promise<PhoneReport> {
  const tap: Limits = { width: PHONE.width, minHeight: TAP_SIZE }, bounds: Limits = { width: PHONE.width, minHeight: 0 }
  const problems: PhoneProblem[] = []
  if (typeof targets === 'string') problems.push(...await (await rootControls(page, targets)).evaluate(inspect, tap))
  else {
    for (const locator of targets.tap ?? []) problems.push(...await locator.evaluateAll(inspect, tap))
    for (const locator of targets.bounds ?? []) problems.push(...await locator.evaluateAll(inspect, bounds))
  }
  return { scrollWidth: await page.evaluate(() => document.documentElement.scrollWidth), problems }
}

/** Fails, naming each element, when the page scrolls sideways or an element is too small or off screen. */
export async function expectFitsPhone(page: Page, targets: PhoneTargets) {
  if (typeof targets !== 'string') {
    for (const locator of [...targets.tap ?? [], ...targets.bounds ?? []]) await expect(locator.first(), `${locator} is not on the page`).toBeVisible()
  }
  const report = await measurePhone(page, targets)
  expect.soft(report.scrollWidth, 'the page scrolls sideways').toBeLessThanOrEqual(PHONE.width)
  expect.soft(report.problems, `elements under ${TAP_SIZE} px tall or outside the screen`).toEqual([])
}

/** Fails when the page scrolls sideways. */
export async function expectNoSidewaysScroll(page: Page) {
  expect.soft(await page.evaluate(() => document.documentElement.scrollWidth), 'the page scrolls sideways').toBeLessThanOrEqual(PHONE.width)
}
