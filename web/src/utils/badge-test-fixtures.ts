// The text and fill colours badges and chips draw, for the palette contrast tests.
//
// A badge draws its text on a fill of a colour mixed into the surface under it: Badge.vue, PostStatusSegments.vue and
// the Posts table's tag chips use `color-mix(in srgb, <fill> <percent>, transparent)`. Badges and chips with no fill of
// their own colour sit on the accent tint. Keep these lists in step with those components; e2e/badge-contrast.spec.ts
// measures the colours the components draw.
import { contrastRatio, mixHex } from './admin-palette'
import type { AdminPalette, AdminTokenName } from './admin-tokens'

interface BadgeFill {
  badge: string
  text: AdminTokenName
  fill: AdminTokenName
  /** Every share of the fill colour the badge is drawn with, in percent. */
  percents: readonly number[]
}

export const BADGE_FILLS: readonly BadgeFill[] = [
  { badge: 'published', text: 'admin-success-text', fill: 'admin-success', percents: [14, 15] },
  { badge: 'draft', text: 'admin-warning-text', fill: 'admin-warning', percents: [14] },
  { badge: 'warning', text: 'admin-warning-text', fill: 'admin-warning', percents: [15] },
  { badge: 'scheduled', text: 'admin-accent-text', fill: 'admin-accent', percents: [16] },
  { badge: 'allow', text: 'admin-success-text', fill: 'admin-success', percents: [15] },
  { badge: 'block', text: 'admin-danger-text', fill: 'admin-danger', percents: [15] },
  { badge: 'private', text: 'admin-fg', fill: 'admin-fg', percents: [10] },
  { badge: 'included tag', text: 'admin-success-text', fill: 'admin-success', percents: [16] },
  { badge: 'excluded tag', text: 'admin-danger-text', fill: 'admin-danger', percents: [16] },
  { badge: 'danger tab', text: 'admin-danger-text', fill: 'admin-danger', percents: [12] },
]

/** Text drawn on the accent tint: grey badges and chips, and accent labels. */
export const TINT_TEXT: readonly { badge: string; text: AdminTokenName }[] = [
  { badge: 'grey badge', text: 'admin-muted' },
  { badge: 'accent label', text: 'admin-accent-text' },
]

/** Status text drawn straight on the page or the surface. */
export const PLAIN_TEXT: readonly AdminTokenName[] = ['admin-success-text', 'admin-warning-text', 'admin-danger-text', 'admin-accent-text']

/** Every badge, chip and status text pair in `palette` under `required`, as readable lines; empty when all pass. */
export function badgeContrastFailures(palette: AdminPalette, required: number): string[] {
  const failures: string[] = []
  const check = (what: string, text: string | undefined, under: string) => {
    if (!text) { failures.push(`${what}: the palette has no text colour`); return }
    const ratio = contrastRatio(text, under)
    if (!(ratio >= required)) failures.push(`${what}: ${text} on ${under} is ${ratio.toFixed(2)}:1`)
  }
  for (const surface of ['admin-bg', 'admin-surface'] as const) {
    const under = palette[surface]
    for (const { badge, text, fill, percents } of BADGE_FILLS) {
      for (const percent of percents) check(`${badge} (${percent}% on ${surface})`, palette[text], mixHex(palette[fill], under, percent / 100))
    }
    for (const text of PLAIN_TEXT) check(`${text} on ${surface}`, palette[text], under)
  }
  for (const { badge, text } of TINT_TEXT) check(`${badge} on admin-accent-soft`, palette[text], palette['admin-accent-soft'])
  return failures
}
