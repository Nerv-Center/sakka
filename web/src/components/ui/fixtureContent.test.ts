import { describe, it, expect } from 'vitest'
import { FIXTURE_LOGIN, FIXTURE_REGISTER } from './fixtureContent'

const logo = '<div class="logo" aria-hidden="true">さ</div>'

describe('sign-in preview mock', () => {
  it('uses the さ brand mark on login and register', () => {
    expect(FIXTURE_LOGIN).toContain(logo)
    expect(FIXTURE_REGISTER).toContain(logo)
  })
})
