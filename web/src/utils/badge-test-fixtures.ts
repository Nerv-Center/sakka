// The text and fill colours badges and chips draw, for the palette contrast tests.
//
// Badge.vue and the Posts table's tag chips mix their fill colour into the surface colour,
// `color-mix(in srgb, <fill> <percent>, var(--admin-surface))` (badge-fills.test.ts checks this), so the fill is
// opaque and the row or page under the badge does not change it. PostStatusSegments.vue mixes into transparent inside
// a pill drawn on the surface. The settings danger tab mixes into transparent over the page or a surface. Badges and
// chips with no fill of their own colour sit on the accent tint. Keep these lists in step with those components;
// e2e/badge-contrast.spec.ts measures the colours the components draw.
import { contrastRatio, mixHex } from './admin-palette'
import type { AdminPalette, AdminTokenName } from './admin-tokens'

interface BadgeFill {
  badge: string
  text: AdminTokenName
  fill: AdminTokenName
  /** Every share of the fill colour the badge is drawn with, in percent. */
  percents: readonly number[]
  /** The colours the fill is mixed into. */
  over: readonly ('admin-bg' | 'admin-surface')[]
}

const SURFACE = ['admin-surface'] as const

/** The UnoCSS status tints (`bg-admin-danger-soft` and so on) behind notices, danger hovers, filter pills and on
 *  toggles, with the text drawn on them. uno.config.ts mixes each fill into the surface at this percent;
 *  badge-fills.test.ts checks the two agree. */
export const STATUS_TINTS: readonly { colour: string; text: AdminTokenName; fill: AdminTokenName; percent: number }[] = [
  { colour: 'admin-danger-soft', text: 'admin-danger-text', fill: 'admin-danger', percent: 12 },
  { colour: 'admin-warning-soft', text: 'admin-warning-text', fill: 'admin-warning', percent: 14 },
  { colour: 'admin-success-soft', text: 'admin-success-text', fill: 'admin-success', percent: 14 },
]

export const BADGE_FILLS: readonly BadgeFill[] = [
  { badge: 'published', text: 'admin-success-text', fill: 'admin-success', percents: [14, 15], over: SURFACE },
  { badge: 'draft', text: 'admin-warning-text', fill: 'admin-warning', percents: [14], over: SURFACE },
  { badge: 'warning', text: 'admin-warning-text', fill: 'admin-warning', percents: [15], over: SURFACE },
  { badge: 'scheduled', text: 'admin-accent-text', fill: 'admin-accent', percents: [16], over: SURFACE },
  { badge: 'allow', text: 'admin-success-text', fill: 'admin-success', percents: [15], over: SURFACE },
  { badge: 'block', text: 'admin-danger-text', fill: 'admin-danger', percents: [15], over: SURFACE },
  { badge: 'private', text: 'admin-fg', fill: 'admin-fg', percents: [10], over: SURFACE },
  { badge: 'included tag', text: 'admin-success-text', fill: 'admin-success', percents: [16], over: SURFACE },
  { badge: 'excluded tag', text: 'admin-danger-text', fill: 'admin-danger', percents: [16], over: SURFACE },
  { badge: 'danger tab', text: 'admin-danger-text', fill: 'admin-danger', percents: [12], over: ['admin-bg', 'admin-surface'] },
  ...STATUS_TINTS.map(({ colour, text, fill, percent }) => ({ badge: colour, text, fill, percents: [percent], over: SURFACE })),
  { badge: 'delete post warning', text: 'admin-fg', fill: 'admin-danger', percents: [12], over: SURFACE },
  { badge: 'publish warnings', text: 'admin-fg', fill: 'admin-warning', percents: [14], over: SURFACE },
]

/** Text drawn on the accent tint: grey badges and chips, accent labels, and success text in hovered rows. Danger text
 *  measures 3.9:1 on the dark tint, so danger hovers use the danger fill instead. */
export const TINT_TEXT: readonly { badge: string; text: AdminTokenName }[] = [
  { badge: 'grey badge', text: 'admin-muted' },
  { badge: 'accent label', text: 'admin-accent-text' },
  { badge: 'success text', text: 'admin-success-text' },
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
  for (const { badge, text, fill, percents, over } of BADGE_FILLS) {
    for (const surface of over) {
      for (const percent of percents) check(`${badge} (${percent}% on ${surface})`, palette[text], mixHex(palette[fill], palette[surface], percent / 100))
    }
  }
  for (const surface of ['admin-bg', 'admin-surface'] as const) {
    for (const text of PLAIN_TEXT) check(`${text} on ${surface}`, palette[text], palette[surface])
  }
  for (const { badge, text } of TINT_TEXT) check(`${badge} on admin-accent-soft`, palette[text], palette['admin-accent-soft'])
  return failures
}
