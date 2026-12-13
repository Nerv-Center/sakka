import { describe, it, expect, vi, beforeEach } from 'vitest'
import { mount, config, flushPromises } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
// Vite's `?raw` suffix (env.d.ts references vite/client, which declares it)
// — the SFC's own source text, for the source-scan test below. Avoids
// node:fs/node:url, which tsconfig.app.json (no @types/node) can't resolve.
import profileSource from './ProfileSection.vue?raw'

const listPasskeys = vi.fn()
const deletePasskey = vi.fn()
const getTotpStatus = vi.fn()
const deleteTotp = vi.fn()
const getUserPreferences = vi.fn()
const patchUserSettings = vi.fn()
const patchProfilePublicContributions = vi.fn()
const patchProfileDisplayName = vi.fn()
const changePassword = vi.fn()
const startPasskeyRegistration = vi.fn()
const finishPasskeyRegistration = vi.fn()
const startTotpSetup = vi.fn()
const confirmTotpSetup = vi.fn()

// ProfileSection now delegates enrollment to usePasskeyEnrollment/useTotpEnrollment,
// which import these client fns directly — mocking at this boundary exercises
// the real composables (and so the real wiring) rather than stubbing them out.
vi.mock('@/api/client', () => ({
  listPasskeys: (...a: unknown[]) => listPasskeys(...a),
  deletePasskey: (...a: unknown[]) => deletePasskey(...a),
  getTotpStatus: (...a: unknown[]) => getTotpStatus(...a),
  deleteTotp: (...a: unknown[]) => deleteTotp(...a),
  getUserPreferences: (...a: unknown[]) => getUserPreferences(...a),
  patchUserSettings: (...a: unknown[]) => patchUserSettings(...a),
  patchProfilePublicContributions: (...a: unknown[]) => patchProfilePublicContributions(...a),
  patchProfileDisplayName: (...a: unknown[]) => patchProfileDisplayName(...a),
  changePassword: (...a: unknown[]) => changePassword(...a),
  startPasskeyRegistration: (...a: unknown[]) => startPasskeyRegistration(...a),
  finishPasskeyRegistration: (...a: unknown[]) => finishPasskeyRegistration(...a),
  startTotpSetup: (...a: unknown[]) => startTotpSetup(...a),
  confirmTotpSetup: (...a: unknown[]) => confirmTotpSetup(...a),
}))

const registerPasskey = vi.fn()
vi.mock('@/utils/webauthn', () => ({
  registerPasskey: (...a: unknown[]) => registerPasskey(...a),
}))

import ProfileSection from './ProfileSection.vue'
import { useAuth } from '@/composables/useAuth'

// German reuses the English messages: a test that switches to it changes only
// how dates and numbers are formatted.
const i18n = createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en, de: en } })
config.global.plugins = [i18n]

// TOTP removal renders a ConfirmModal, which (via BaseModal) teleports to
// body; stub Teleport so the teleported content stays in the wrapper's own
// tree and is reachable via w.find/get (see ConfirmModal.test.ts for the
// same pattern). No existing test below mounts the modal, so this is a
// no-op for all of them — ConfirmModal only renders once askRemoveTotp() runs.
function mountProfile() {
  return mount(ProfileSection, {
    global: {
      stubs: {
        Teleport: true,
      },
    },
  })
}

beforeEach(() => {
  listPasskeys.mockReset().mockResolvedValue([])
  deletePasskey.mockReset().mockResolvedValue({ deleted: 1 })
  getTotpStatus.mockReset().mockResolvedValue({ enabled: false, enrolled_at: null })
  deleteTotp.mockReset().mockResolvedValue(undefined)
  getUserPreferences.mockReset().mockResolvedValue({ preferences: {} })
  patchUserSettings.mockReset().mockResolvedValue({ values: {}, restart_required: [] })
  patchProfilePublicContributions.mockReset().mockResolvedValue(undefined)
  patchProfileDisplayName.mockReset().mockResolvedValue({ display_name: 'Flynn' })
  changePassword.mockReset().mockResolvedValue(undefined)
  startPasskeyRegistration.mockReset()
  finishPasskeyRegistration.mockReset()
  startTotpSetup.mockReset()
  confirmTotpSetup.mockReset()
  registerPasskey.mockReset()

  const { user } = useAuth()
  user.value = {
    id: 1,
    username: 'flynn',
    role: 'admin',
    display_name: 'Flynn',
    public_contributions: false,
  }
})

describe('ProfileSection — structure', () => {
  it('renders the Account card with username/role/display-name and a Signed-in badge', async () => {
    const w = mountProfile()
    await flushPromises()
    expect(w.text()).toContain('Account')
    expect(w.text()).toContain('flynn')
    expect(w.text()).toContain('Admin')
    expect(w.text()).toContain('Signed in')
    const input = w.find<HTMLInputElement>('[data-setting-id="display_name"] input')
    expect(input.exists()).toBe(true)
    expect(input.element.value).toBe('Flynn')
  })

  it('shows no saved-automatically text on the Preferences card', async () => {
    const w = mountProfile()
    await flushPromises()
    expect(w.text()).not.toContain('Saved automatically')
  })

  it('renders every SectionCard', async () => {
    const w = mountProfile()
    await flushPromises()
    for (const heading of [
      'Account', 'Change password', 'Public contributions',
      'Passkeys', 'Two-factor authentication', 'Preferences',
    ]) {
      expect(w.text()).toContain(heading)
    }
  })
})

describe('ProfileSection — zero hardcoded English in the template', () => {
  it('the previously-hardcoded literals no longer appear as raw template text', () => {
    const templateMatch = profileSource.match(/<template>([\s\S]*)<\/template>/)
    expect(templateMatch).not.toBeNull()
    // Strip HTML comments first — this test is about user-visible hardcoded
    // text, not developer section markers like `<!-- Passkeys -->`, which
    // legitimately echo the section name and are never rendered.
    const template = templateMatch![1]!.replace(/<!--[\s\S]*?-->/g, '')

    const hardcodedLiterals = [
      'Two-factor authentication',
      'Add passkey',
      'No passkeys registered yet.',
      'Passkeys',
      'Account',
      'Username',
      'Role',
      'Display name',
      'Preferences',
    ]
    for (const literal of hardcodedLiterals) {
      expect(template).not.toContain(literal)
    }
  })
})

describe('ProfileSection — passkeys', () => {
  it('shows the empty state when there are no passkeys', async () => {
    const w = mountProfile()
    await flushPromises()
    expect(w.text()).toContain('No passkeys registered yet.')
  })

  it('Add passkey reveals the name form; Cancel hides it', async () => {
    const w = mountProfile()
    await flushPromises()
    const addBtn = w.findAll('button').find(b => b.text().includes('Add passkey'))!
    await addBtn.trigger('click')
    expect(w.find('input[placeholder*="Passkey name"]').exists()).toBe(true)

    const cancelBtn = w.findAll('button').find(b => b.text() === 'Cancel')!
    await cancelBtn.trigger('click')
    expect(w.find('input[placeholder*="Passkey name"]').exists()).toBe(false)
  })

  it('lists fetched passkeys and Remove deletes one', async () => {
    listPasskeys.mockResolvedValueOnce([{ id: 7, name: 'MacBook', created_at: 1700000000, last_used_at: null }])
    const w = mountProfile()
    await flushPromises()
    expect(w.text()).toContain('MacBook')

    const removeBtn = w.findAll('button').find(b => b.text() === 'Remove')!
    await removeBtn.trigger('click')
    await flushPromises()

    expect(deletePasskey).toHaveBeenCalledWith(7)
    expect(w.text()).not.toContain('MacBook')
  })

  it('registering a passkey runs the WebAuthn ceremony (via the composable) and adds it to the list', async () => {
    startPasskeyRegistration.mockResolvedValue({ state_id: 's1', options: { publicKey: {} } })
    registerPasskey.mockResolvedValue({ id: 'cred1' })
    finishPasskeyRegistration.mockResolvedValue({ id: 9, name: 'YubiKey', created_at: 1700000000, last_used_at: null })

    const w = mountProfile()
    await flushPromises()
    await w.findAll('button').find(b => b.text().includes('Add passkey'))!.trigger('click')
    await w.find('input[placeholder*="Passkey name"]').setValue('YubiKey')
    // Disambiguate from the Change-password form, which is earlier in the
    // DOM and would otherwise be what a bare w.find('form') returns.
    await w.findAll('form').find(f => f.find('input[placeholder*="Passkey name"]').exists())!.trigger('submit.prevent')
    await flushPromises()

    expect(finishPasskeyRegistration).toHaveBeenCalledWith('s1', 'YubiKey', { id: 'cred1' })
    expect(w.text()).toContain('YubiKey')
    // The form collapses back on success (onEnrolled resets showNameForm).
    expect(w.find('input[placeholder*="Passkey name"]').exists()).toBe(false)
  })
})

describe('ProfileSection — display name', () => {
  it('seeds the row input from the current user', async () => {
    const w = mountProfile()
    await flushPromises()
    const input = w.find<HTMLInputElement>('[data-setting-id="display_name"] input')
    expect(input.element.value).toBe('Flynn')
  })

  it('editing and saving calls the API with the trimmed value', async () => {
    patchProfileDisplayName.mockResolvedValueOnce({ display_name: 'Flynn Rider' })
    const w = mountProfile()
    await flushPromises()

    const input = w.find('[data-setting-id="display_name"] input')
    await input.setValue('  Flynn Rider  ')
    await input.trigger('keydown', { key: 'Enter' })
    await flushPromises()

    expect(patchProfileDisplayName).toHaveBeenCalledWith('Flynn Rider')
    expect((input.element as HTMLInputElement).value).toBe('Flynn Rider')
  })

  it('submitting an empty value clears the display name', async () => {
    patchProfileDisplayName.mockResolvedValueOnce({ display_name: null })
    const w = mountProfile()
    await flushPromises()

    const input = w.find('[data-setting-id="display_name"] input')
    await input.setValue('')
    await input.trigger('keydown', { key: 'Enter' })
    await flushPromises()

    expect(patchProfileDisplayName).toHaveBeenCalledWith('')
    expect((input.element as HTMLInputElement).value).toBe('')
  })

  it('renders an error banner when saving fails, without touching the input value', async () => {
    patchProfileDisplayName.mockRejectedValueOnce(new Error('server exploded'))
    const w = mountProfile()
    await flushPromises()

    const input = w.find('[data-setting-id="display_name"] input')
    await input.setValue('Bad Name')
    await input.trigger('keydown', { key: 'Enter' })
    await flushPromises()

    expect(w.text()).toContain('server exploded')
    expect((input.element as HTMLInputElement).value).toBe('Bad Name')
  })

  it('renders the server\'s validation message on a 400, not the generic fallback', async () => {
    // client.ts's patchProfileDisplayName surfaces the server's actual
    // `{"error": "..."}` body (see client.test.ts for the fetch-level
    // regression test) — this confirms the component renders that message
    // verbatim rather than replacing it with a generic fallback.
    patchProfileDisplayName.mockRejectedValueOnce(new Error('Display name must be 64 characters or fewer'))
    const w = mountProfile()
    await flushPromises()

    const input = w.find('[data-setting-id="display_name"] input')
    await input.setValue('a'.repeat(65))
    await input.trigger('keydown', { key: 'Enter' })
    await flushPromises()

    expect(w.text()).toContain('Display name must be 64 characters or fewer')
    expect(w.text()).not.toContain('Failed to update display name')
  })
})

describe('ProfileSection — public contributions (behavior unchanged)', () => {
  it('the optimistic row toggle calls the API', async () => {
    const w = mountProfile()
    await flushPromises()
    const toggle = w.find('[data-setting-id="public_contributions"] [role="switch"]')
    expect(toggle.exists()).toBe(true)

    await toggle.trigger('click')
    expect(patchProfilePublicContributions).toHaveBeenCalledWith(true)
  })
})

describe('ProfileSection — two-factor', () => {
  it('shows the "Not enabled" status badge and the setup button when TOTP is off', async () => {
    const w = mountProfile()
    await flushPromises()
    expect(w.text()).toContain('Not enabled')
    expect(w.text()).toContain('Set up authenticator app')
  })

  it('starting setup (via the composable) shows the secret and a 6-digit code field', async () => {
    startTotpSetup.mockResolvedValue({ secret: 'ABC123', otpauth_uri: 'otpauth://totp/x' })
    const w = mountProfile()
    await flushPromises()

    const setupBtn = w.findAll('button').find(b => b.text().includes('Set up authenticator app'))!
    await setupBtn.trigger('click')
    await flushPromises()

    expect(w.text()).toContain('ABC123')
    expect(w.find('input[placeholder="000000"]').exists()).toBe(true)
  })

  it('shows the "Enabled" status badge and the remove flow when TOTP is already on', async () => {
    getTotpStatus.mockResolvedValueOnce({ enabled: true, enrolled_at: 1700000000 })
    const w = mountProfile()
    await flushPromises()

    expect(w.text()).toContain('Enabled')
    expect(w.text()).toContain('Authenticator app is set up.')
    expect(w.findAll('button').some(b => b.text() === 'Remove authenticator app')).toBe(true)
  })

  it('askRemoveTotp opens the ConfirmModal; confirming calls deleteTotp and turns TOTP off', async () => {
    getTotpStatus.mockResolvedValueOnce({ enabled: true, enrolled_at: 1700000000 })
    const w = mountProfile()
    await flushPromises()

    expect(w.find('[data-testid="confirm-modal-confirm"]').exists()).toBe(false)

    const removeBtn = w.findAll('button').find(b => b.text() === 'Remove authenticator app')!
    await removeBtn.trigger('click')

    expect(w.find('[data-testid="confirm-modal-confirm"]').exists()).toBe(true)
    expect(w.text()).toContain('Remove your authenticator app? You will only be able to sign in with password or passkey.')

    await w.get('[data-testid="confirm-modal-confirm"]').trigger('click')
    await flushPromises()

    expect(deleteTotp).toHaveBeenCalledTimes(1)
    expect(w.find('[data-testid="confirm-modal-confirm"]').exists()).toBe(false)
    expect(w.text()).toContain('Not enabled')
    expect(w.text()).toContain('Set up authenticator app')
  })

  it('shows "Configured <date>" under the enabled state in the UI language, formatted the same way passkey dates are', async () => {
    const enrolledAt = 1700000000
    getTotpStatus.mockResolvedValueOnce({ enabled: true, enrolled_at: enrolledAt })
    listPasskeys.mockResolvedValueOnce([{ id: 7, name: 'MacBook', created_at: enrolledAt, last_used_at: null }])
    // Explicit locales: the expected text must not depend on the machine running the test.
    const dateIn = (locale: string) => new Date(enrolledAt * 1000).toLocaleDateString(locale, {
      year: 'numeric', month: 'short', day: 'numeric',
    })
    expect(dateIn('de')).not.toBe(dateIn('en'))

    const w = mountProfile()
    await flushPromises()
    expect(w.text()).toContain(`Configured ${dateIn('en')}`)
    expect(w.text()).toContain(`Added ${dateIn('en')}`)

    // A date in the system locale would read the same in both languages.
    i18n.global.locale.value = 'de'
    try {
      await flushPromises()
      expect(w.text()).toContain(`Configured ${dateIn('de')}`)
      expect(w.text()).toContain(`Added ${dateIn('de')}`)
    } finally {
      i18n.global.locale.value = 'en'
    }
  })

  it('does not show a Configured date when TOTP is disabled', async () => {
    const w = mountProfile()
    await flushPromises()

    expect(w.text()).toContain('Not enabled')
    expect(w.text()).not.toContain('Configured')
  })
})

describe('ProfileSection — preferences', () => {
  it('renders the FAB toggle with an aria-label', async () => {
    const w = mountProfile()
    await flushPromises()
    const switches = w.findAll('[role="switch"]')
    const fabSwitch = switches[switches.length - 1]!
    expect(fabSwitch.attributes('aria-label')).toBeTruthy()
  })

  it('keeps the FAB row busy through the debounce and backend save', async () => {
    vi.useFakeTimers()
    try {
      const w = mountProfile()
      await flushPromises()
      const row = w.get('[data-setting-id="editor_fab_visible"]')
      const toggle = row.get('[role="switch"]')

      await toggle.trigger('click')
      expect(toggle.attributes('disabled')).toBeDefined()
      await vi.advanceTimersByTimeAsync(499)
      expect(patchUserSettings).not.toHaveBeenCalled()
      await vi.advanceTimersByTimeAsync(1)
      await flushPromises()

      expect(patchUserSettings).toHaveBeenCalledWith({ editor_fab_visible: 'false' })
      expect(toggle.attributes('disabled')).toBeUndefined()
    } finally {
      await vi.runOnlyPendingTimersAsync()
      vi.useRealTimers()
    }
  })
})
