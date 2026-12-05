import { describe, it, expect } from 'vitest'
import { AUTH_STYLES, FIXTURE_LOGIN, FIXTURE_REGISTER } from './fixtureContent'
import authShell from '../auth/AuthShell.vue?raw'

const logo = '<div class="logo" aria-hidden="true">さ</div>'
const rule = /@supports[^{]*\{[^@]*color\(from var\(--accent\) srgb-linear/

describe('sign-in preview mock', () => {
  it('uses the さ brand mark on login and register', () => {
    expect(FIXTURE_LOGIN).toContain(logo)
    expect(FIXTURE_REGISTER).toContain(logo)
  })

  it('picks the Sign in text colour from the accent in CSS', () => {
    expect(AUTH_STYLES).toMatch(rule)
  })

  it('has the same rule as the live sign-in pages', () => {
    expect(authShell).toMatch(rule)
  })
})
