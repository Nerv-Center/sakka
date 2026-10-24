import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { test, expect } from './fixtures'

// Checks public pages against the CSS standard exported by
// `cargo test -p sakka-css export_standard -- --ignored`.

interface Named { name: string; class: string }
interface StandardObject { name: string; class: string; parts: Named[]; variants: Named[] }
interface Standard { objects: StandardObject[]; legacy: { class: string; reason: string }[] }

const standard: Standard = JSON.parse(
  readFileSync(fileURLToPath(new URL('./data/css-standard.json', import.meta.url)), 'utf8'),
)

// Each object task adds the objects its pages must show.
export const REQUIRED_OBJECTS: { page: string; objects: string[] }[] = [
  { page: '/', objects: ['page', 'content', 'site-header', 'site-footer'] },
]

const standardClasses = new Set(
  standard.objects.flatMap((o) => [o.class, ...o.parts.map((p) => p.class), ...o.variants.map((v) => v.class)]),
)

// The admin bar is not themeable and stays outside the standard.
const EXCLUDED_PREFIXES = ['sakka-bar']

function isAllowed(cls: string): boolean {
  if (standardClasses.has(cls)) return true
  if (EXCLUDED_PREFIXES.some((p) => cls.startsWith(p))) return true
  return standard.legacy.some((l) =>
    l.class.endsWith('-*') ? cls.startsWith(l.class.slice(0, -1)) : cls === l.class,
  )
}

for (const { page: path, objects } of REQUIRED_OBJECTS) {
  test.describe(`CSS standard on ${path}`, () => {
    test.beforeEach(async ({ page }) => {
      await page.goto(path, { waitUntil: 'load' })
    })

    test('every required object appears', async ({ page }) => {
      for (const name of objects) {
        await expect(page.locator(`.sakka-${name}`).first(), `sakka-${name}`).toBeAttached()
      }
    })

    test('every sakka class is in the standard', async ({ page }) => {
      const classes = await page.evaluate(() => {
        const found = new Set<string>()
        for (const el of document.querySelectorAll('[class]')) {
          for (const c of el.classList) if (c.startsWith('sakka-')) found.add(c)
        }
        return [...found]
      })
      expect(classes.filter((c) => !isAllowed(c))).toEqual([])
    })

    test('parts sit inside their object', async ({ page }) => {
      for (const o of standard.objects) {
        for (const part of o.parts) {
          const outside = await page.evaluate(
            ({ partClass, objectClass }) =>
              [...document.querySelectorAll(`.${partClass}`)].filter((el) => !el.closest(`.${objectClass}`)).length,
            { partClass: part.class, objectClass: o.class },
          )
          expect(outside, `${part.class} outside ${o.class}`).toBe(0)
        }
      }
    })

    test('variants sit on their object', async ({ page }) => {
      for (const o of standard.objects) {
        for (const variant of o.variants) {
          const bare = await page.evaluate(
            ({ variantClass, objectClass }) =>
              [...document.querySelectorAll(`.${variantClass}`)].filter((el) => !el.classList.contains(objectClass)).length,
            { variantClass: variant.class, objectClass: o.class },
          )
          expect(bare, `${variant.class} without ${o.class}`).toBe(0)
        }
      }
    })
  })
}
