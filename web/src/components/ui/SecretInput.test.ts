import { describe, it, expect } from 'vitest'
import { mount, config } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]
import SecretInput from './SecretInput.vue'

it('inline mode keeps an accessible name without duplicate labels or status', async () => {
  const w = mount(SecretInput, { props: { label: 'API Key', isSet: true, inline: true } })
  expect(w.find('label').classes()).toContain('sr-only')
  expect(w.text()).not.toContain('Configured')
  await w.get('[data-testid="secret-rotate"]').trigger('click')
  expect(w.get('input').attributes('aria-label')).toBe('API Key')
})

describe('SecretInput — unset state', () => {
  it('shows the password input and no configured badge/rotate/clear', () => {
    const w = mount(SecretInput, { props: { label: 'API Key', isSet: false } })
    const input = w.find('[data-testid="secret-input"]')
    expect(input.exists()).toBe(true)
    expect(input.attributes('type')).toBe('password')
    expect(input.classes()).toContain('input-base')
    expect(w.find('[data-testid="secret-rotate"]').exists()).toBe(false)
    expect(w.find('[data-testid="secret-clear"]').exists()).toBe(false)
    expect(w.text()).not.toContain('Configured')
  })

  it('the Set button reads "Set" and is disabled when the input is empty', () => {
    const w = mount(SecretInput, { props: { label: 'API Key', isSet: false } })
    const setBtn = w.find('[data-testid="secret-set"]')
    expect(setBtn.text()).toBe('Set')
    expect(setBtn.attributes('disabled')).toBeDefined()
  })

  it('the Set button is disabled while loading, even with a value typed', async () => {
    const w = mount(SecretInput, { props: { label: 'API Key', isSet: false, loading: true } })
    await w.find('[data-testid="secret-input"]').setValue('abc')
    expect(w.find('[data-testid="secret-set"]').attributes('disabled')).toBeDefined()
  })

  it('typing a value and clicking secret-set emits set with the value and clears the input', async () => {
    const w = mount(SecretInput, { props: { label: 'API Key', isSet: false } })
    await w.find('[data-testid="secret-input"]').setValue('super-secret-value')
    await w.find('[data-testid="secret-set"]').trigger('click')
    expect(w.emitted('set')).toEqual([['super-secret-value']])
    expect((w.find('[data-testid="secret-input"]').element as HTMLInputElement).value).toBe('')
  })

  it('uses a default placeholder when none is given, and a custom one when provided', () => {
    const withDefault = mount(SecretInput, { props: { label: 'API Key', isSet: false } })
    expect(withDefault.find('[data-testid="secret-input"]').attributes('placeholder')).toBe('Enter a value')

    const withCustom = mount(SecretInput, { props: { label: 'API Key', isSet: false, placeholder: 'sk-...' } })
    expect(withCustom.find('[data-testid="secret-input"]').attributes('placeholder')).toBe('sk-...')
  })

  it('renders the hint when provided', () => {
    const w = mount(SecretInput, { props: { label: 'API Key', isSet: false, hint: 'Free tier: 1,000/day' } })
    expect(w.text()).toContain('Free tier: 1,000/day')
  })
})

describe('SecretInput — configured state', () => {
  it('shows the configured badge, rotate and clear, and never an input/value', () => {
    const w = mount(SecretInput, { props: { label: 'API Key', isSet: true } })
    expect(w.find('[data-testid="secret-input"]').exists()).toBe(false)
    expect(w.text()).toContain('Configured')
    expect(w.find('[data-testid="secret-rotate"]').exists()).toBe(true)
    expect(w.find('[data-testid="secret-clear"]').exists()).toBe(true)
  })

  it('clicking secret-clear emits clear', async () => {
    const w = mount(SecretInput, { props: { label: 'API Key', isSet: true } })
    await w.find('[data-testid="secret-clear"]').trigger('click')
    expect(w.emitted('clear')).toHaveLength(1)
  })

  it('rotate and clear are disabled while loading', () => {
    const w = mount(SecretInput, { props: { label: 'API Key', isSet: true, loading: true } })
    expect(w.find('[data-testid="secret-rotate"]').attributes('disabled')).toBeDefined()
    expect(w.find('[data-testid="secret-clear"]').attributes('disabled')).toBeDefined()
  })

  it('clicking secret-rotate reveals the password input, hides the badge, and the commit button reads "Save"', async () => {
    const w = mount(SecretInput, { props: { label: 'API Key', isSet: true } })
    await w.find('[data-testid="secret-rotate"]').trigger('click')
    expect(w.text()).not.toContain('Configured')
    expect(w.find('[data-testid="secret-rotate"]').exists()).toBe(false)
    const input = w.find('[data-testid="secret-input"]')
    expect(input.exists()).toBe(true)
    expect(input.attributes('type')).toBe('password')
    expect(w.find('[data-testid="secret-set"]').text()).toBe('Save')
  })

  it('rotating then entering a value and clicking secret-set emits set, then collapses back to the configured row', async () => {
    const w = mount(SecretInput, { props: { label: 'API Key', isSet: true } })
    await w.find('[data-testid="secret-rotate"]').trigger('click')
    await w.find('[data-testid="secret-input"]').setValue('new-value')
    await w.find('[data-testid="secret-set"]').trigger('click')
    expect(w.emitted('set')).toEqual([['new-value']])
    // Collapses immediately — the component owns its own rotate/typed-value
    // lifecycle rather than waiting on the parent to flip `isSet` back after
    // the API round-trip (isSet is still `true` here, unchanged).
    expect(w.find('[data-testid="secret-input"]').exists()).toBe(false)
    expect(w.text()).toContain('Configured')
  })
})

it('puts the phone size hooks on the field and the Set button', () => {
  const w = mount(SecretInput, { props: { label: 'API Key', isSet: false } })
  expect(w.get('[data-testid="secret-input"]').classes()).toContain('secret-input__field')
  expect(w.get('[data-testid="secret-set"]').classes()).toContain('secret-input__btn')
})
