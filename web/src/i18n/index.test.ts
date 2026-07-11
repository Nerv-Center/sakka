import { describe, it, expect, vi, afterEach } from 'vitest'
import { createI18n } from 'vue-i18n'
import en from './locales/en.json'

// Regression test: a message value that starts a token with a bare "@" (e.g.
// an email address) collides with vue-i18n's linked-message syntax
// (`@:some.key`). @intlify/core-base's compiler recovers in dev (logs
// "Message compilation error" via console.error) but literally `throw`s in a
// production build (it only swallows the error when NODE_ENV !== 'production')
// — i.e. this crashes IntegrationsSettings.vue's render in the deployed app.
describe('en locale messages', () => {
  afterEach(() => {
    vi.unstubAllEnvs()
    vi.restoreAllMocks()
  })

  it('does not throw when resolved in a production build and still resolves the literal @', () => {
    vi.stubEnv('NODE_ENV', 'production')
    const i18n = createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })
    let resolved = ''
    expect(() => {
      resolved = i18n.global.t('settings.integrationsSettings.getipintel.emailPlaceholder')
    }).not.toThrow()
    expect(resolved).toBe('admin@example.com')
  })

  it('does not log a message-compilation error in dev either', () => {
    const errorSpy = vi.spyOn(console, 'error').mockImplementation(() => {})
    const i18n = createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })
    i18n.global.t('settings.integrationsSettings.getipintel.emailPlaceholder')
    expect(errorSpy).not.toHaveBeenCalled()
  })
})
