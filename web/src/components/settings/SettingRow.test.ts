import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'
import { mount, flushPromises, enableAutoUnmount, config } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/messages'

// The Vite i18n plugin precompiles en.json into message functions, so
// `en.settings.row.saved` is a function here, not a string. Every expected
// string is resolved through the same i18n instance the component uses.
const i18n = createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })
config.global.plugins = [i18n]
const tr = (key: string, args: Record<string, unknown> = {}) => i18n.global.t(key, args)

vi.mock('@/api/client', () => ({
  patchInstanceSettings: vi.fn(),
  patchUserSettings: vi.fn(),
  patchSpaceSettings: vi.fn(),
  lastRestartRequired: { value: [] as string[] },
}))
import { patchInstanceSettings, patchSpaceSettings } from '@/api/client'
import type { PatchSettingsResponse } from '@/api/client'
import SettingRow from './SettingRow.vue'
import settingRowSource from './SettingRow.vue?raw'
import NumberStepper from '@/components/ui/NumberStepper.vue'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import { INSTANCE_SCOPE, spaceScope } from '@/settings/scope'
import { SAVED_DWELL_MS } from '@/composables/useSettingCommit'

const ok = () => vi.mocked(patchInstanceSettings).mockResolvedValueOnce({ values: {}, restart_required: [] })
const fail = (m: string) => vi.mocked(patchInstanceSettings).mockRejectedValueOnce(new Error(m))
// Each case names only the props it cares about, so the merged object is
// cast to the row's own prop type rather than spelled out per mount.
type RowProps = InstanceType<typeof SettingRow>['$props']
const mountRow = (props: Record<string, unknown>, slots = {}) =>
  mount(SettingRow, { props: { scope: INSTANCE_SCOPE, ...props } as unknown as RowProps, slots, attachTo: document.body })

/** ConfirmModal teleports to <body>, outside the row's root node, so it is
 *  reached through the document rather than the wrapper. */
const inBody = (selector: string): HTMLElement => {
  const el = document.querySelector<HTMLElement>(selector)
  if (!el) throw new Error(`no element matching ${selector} in the document`)
  return el
}
const clickInBody = async (selector: string) => {
  inBody(selector).click()
  await flushPromises()
}

enableAutoUnmount(afterEach)
beforeEach(() => { vi.useFakeTimers(); vi.mocked(patchInstanceSettings).mockReset() })
afterEach(() => { vi.useRealTimers(); document.body.innerHTML = '' })

describe('control derivation', () => {
  it('bool renders a switch that commits on click', async () => {
    ok()
    const w = mountRow({ keyName: 'media.convert.webp', initialValue: false })
    const sw = w.get('[role="switch"]')
    await sw.trigger('click'); await flushPromises()
    expect(patchInstanceSettings).toHaveBeenCalledWith({ 'media.convert.webp': true })
    expect(sw.attributes('aria-checked')).toBe('true')
    expect(w.attributes('data-state')).toBe('idle')
  })
  // Every key used in this file has its strings from the general + media
  // sections; other pages' keys get theirs with their own page.
  it('enum with <= 3 values renders a radiogroup', () => {
    const w = mountRow({ keyName: 'site.default_visibility', initialValue: 'unlisted' })
    expect(w.findAll('[role="radio"]').length).toBe(3)
    expect(w.text()).toContain(tr('settings.fields.site.default_visibility.options.unlisted'))
  })
  it('enum with more than 3 values renders a select that lists the unset option first', () => {
    const w = mountRow({ keyName: 'header.logo_size', initialValue: '' })
    const options = w.getComponent(SearchSelect).props('options') as { name: string; slug: string }[]
    expect(options.map(o => o.slug)).toEqual(['', 'small', 'medium', 'large'])
    expect(options[0]!.name).toBe(tr('settings.fields.header.logo_size.options.none'))
  })
  it('shows the unset default as muted placeholder text that a set value replaces', () => {
    const unset = mountRow({ keyName: 'security.abuseipdb_daily_quota', initialValue: undefined, numericPlaceholder: 1000 })
    const shown = unset.get('[data-testid="stepper-value"]')
    expect((shown.element as HTMLInputElement).value).toBe('1000')
    expect(shown.classes()).toContain('is-placeholder')
    const set = mountRow({ keyName: 'security.abuseipdb_daily_quota', initialValue: 5000, numericPlaceholder: 1000 })
    const value = set.get('[data-testid="stepper-value"]')
    expect((value.element as HTMLInputElement).value).toBe('5000')
    expect(value.classes()).not.toContain('is-placeholder')
  })
  it('uint renders a stepper (two step buttons)', () => {
    const w = mountRow({ keyName: 'invite_ttl_hours', initialValue: 72 })
    expect(w.findAll('button').length).toBeGreaterThanOrEqual(2)
    expect(w.find('[role="switch"]').exists()).toBe(false)
  })
  it('passes explicit numeric bounds and a fractional step to the stepper', () => {
    const w = mountRow({
      keyName: 'split-ratio', initialValue: 50,
      label: 'Split ratio', description: 'Editor split.',
      numericMin: 15, numericMax: 85, numericStep: 0.5,
    })
    const stepper = w.getComponent(NumberStepper)
    expect(stepper.props('min')).toBe(15)
    expect(stepper.props('max')).toBe(85)
    expect(stepper.props('step')).toBe(0.5)
  })
  it('str renders a 320px text input; multiline renders a textarea', () => {
    expect(mountRow({ keyName: 'site.title', initialValue: 'x' }).find('input[type="text"]').exists()).toBe(true)
    expect(mountRow({ keyName: 'site.description', initialValue: 'x', multiline: true }).find('textarea').exists()).toBe(true)
  })
  it('the default slot replaces the control and receives commit', async () => {
    ok()
    const w = mountRow({ keyName: 'site.title', initialValue: 'x' }, {
      default: `<template #default="{ value, commit }"><button data-testid="custom" @click="commit('Custom title')">{{ value }}</button></template>`,
    })
    expect(w.find('input').exists()).toBe(false)
    await w.get('[data-testid="custom"]').trigger('click'); await flushPromises()
    expect(patchInstanceSettings).toHaveBeenCalledWith({ 'site.title': 'Custom title' })
  })
  it('lets a string-backed slot opt into atomic commit semantics', async () => {
    let reject!: (error: Error) => void
    vi.mocked(patchInstanceSettings).mockReturnValueOnce(new Promise((_resolve, rej) => { reject = rej }))
    const w = mountRow({ keyName: 'site.title', initialValue: 'Old', commitMode: 'atomic' }, {
      default: `<template #default="{ value, commit }"><button data-testid="custom" @click="commit('New')">{{ value }}</button></template>`,
    })
    await w.get('[data-testid="custom"]').trigger('click')
    expect(w.get('[data-testid="custom"]').text()).toBe('New')
    reject(new Error('rejected'))
    await flushPromises()
    expect(w.get('[data-testid="custom"]').text()).toBe('Old')
  })
  it('control="text" with a non-manifest key skips the manifest and shows no badge', async () => {
    const commitFn = vi.fn(async () => {})
    const w = mountRow({ keyName: 'display_name', control: 'text', initialValue: 'a', label: 'Display name', description: 'Shown instead of your username.', commitFn })
    expect(w.find('[data-badge]').exists()).toBe(false)
    const input = w.get('input')
    await input.setValue('b'); await input.trigger('keydown', { key: 'Enter' }); await flushPromises()
    expect(commitFn).toHaveBeenCalledWith('b', false)
    expect(patchInstanceSettings).not.toHaveBeenCalled()
  })
})

describe('strict numbers', () => {
  const stepperValue = (w: ReturnType<typeof mountRow>) => w.get('[data-testid="stepper-value"]')
  const refused = (min: number, max: number, key = 'settings.row.wholeNumberRange') =>
    tr('settings.row.notSaved', { message: tr(key, { min, max }) })

  it('shows an error and saves nothing for a number outside the bounds or not whole', async () => {
    const w = mountRow({ keyName: 'invite_ttl_hours', initialValue: 72, numericStrict: true })
    const input = stepperValue(w)
    for (const typed of ['0', '9000', '2.5', 'x']) {
      await input.setValue(typed); await input.trigger('blur'); await flushPromises()
      expect(w.get('[data-description]').text(), typed).toBe(refused(1, 8760))
      expect(input.attributes('aria-invalid'), typed).toBe('true')
      expect(w.find('[data-action="retry"]').exists(), typed).toBe(false)
    }
    expect(patchInstanceSettings).not.toHaveBeenCalled()
  })
  it('clears the error and saves once a valid number is entered', async () => {
    ok()
    const w = mountRow({ keyName: 'invite_ttl_hours', initialValue: 72, numericStrict: true })
    const input = stepperValue(w)
    await input.setValue('0'); await input.trigger('blur'); await flushPromises()
    await input.setValue('168'); await input.trigger('keydown', { key: 'Enter' }); await flushPromises()
    expect(patchInstanceSettings).toHaveBeenCalledTimes(1)
    expect(patchInstanceSettings).toHaveBeenCalledWith({ invite_ttl_hours: 168 })
    expect(w.get('[data-description]').text()).toBe('')
    expect(input.attributes('aria-invalid')).toBeUndefined()
    expect((input.element as HTMLInputElement).value).toBe('168')
  })
  it('names the range without "whole" for a decimal setting', async () => {
    const w = mountRow({
      keyName: 'split-ratio', initialValue: 50, numericStrict: true,
      label: 'Split ratio', description: 'Editor split.',
    })
    const input = stepperValue(w)
    await input.setValue('150'); await input.trigger('blur'); await flushPromises()
    expect(w.get('[data-description]').text()).toBe(refused(0, 100, 'settings.row.numberRange'))
  })
  it('keeps clamping without numericStrict', async () => {
    ok()
    const w = mountRow({ keyName: 'invite_ttl_hours', initialValue: 72 })
    await stepperValue(w).setValue('100000'); await flushPromises()
    expect(patchInstanceSettings).toHaveBeenCalledWith({ invite_ttl_hours: 8760 })
  })
})

describe('badges', () => {
  it('restart_required shows the restart badge', () => {
    expect(mountRow({ keyName: 'base_url', initialValue: 'http://x' }).text()).toContain(tr('settings.row.restart'))
  })
  it('no badge on a plain key', () => {
    expect(mountRow({ keyName: 'site.title', initialValue: 'x' }).find('[data-badge]').exists()).toBe(false)
  })
  it('uses secretSet rather than the write-only value for secret badges', async () => {
    const w = mountRow({ keyName: 'security.abuseipdb_key', initialValue: '', secretSet: false })
    expect(w.text()).toContain(tr('settings.row.secretNotSet'))
    await w.setProps({ secretSet: true })
    expect(w.text()).toContain(tr('settings.row.secretSet'))
  })
})

describe('text commit', () => {
  it('Enter commits, shows the tick and Saved. Undo in the description, then restores', async () => {
    ok()
    const w = mountRow({ keyName: 'site.title', initialValue: 'Old' })
    const input = w.get('input')
    await input.setValue('New'); await input.trigger('keydown', { key: 'Enter' }); await flushPromises()
    expect(patchInstanceSettings).toHaveBeenCalledWith({ 'site.title': 'New' })
    expect(w.attributes('data-state')).toBe('saved')
    expect(w.get('[data-slot-icon]').attributes('data-icon')).toBe('tick')
    expect(w.get('[data-description]').text()).toBe(`${tr('settings.row.saved')}. ${tr('settings.row.undo')}`)
    await vi.advanceTimersByTimeAsync(SAVED_DWELL_MS); await flushPromises()
    expect(w.attributes('data-state')).toBe('idle')
    expect(w.get('[data-description]').text()).toBe('')
  })
  it('blur commits; an unchanged value does not', async () => {
    const w = mountRow({ keyName: 'site.title', initialValue: 'Old' })
    await w.get('input').trigger('blur'); await flushPromises()
    expect(patchInstanceSettings).not.toHaveBeenCalled()
  })
  it('Escape reverts the draft and blurs', async () => {
    const w = mountRow({ keyName: 'site.title', initialValue: 'Old' })
    const input = w.get('input')
    await input.setValue('typing'); await input.trigger('keydown', { key: 'Escape' })
    expect((input.element as HTMLInputElement).value).toBe('Old')
  })
  it('does not commit Enter while an IME composition is active', async () => {
    const w = mountRow({ keyName: 'site.title', initialValue: 'Old' })
    const input = w.get('input')
    await input.setValue('Composing')
    await input.trigger('keydown', { key: 'Enter', isComposing: true })
    await flushPromises()
    expect(patchInstanceSettings).not.toHaveBeenCalled()
  })

  it('accepts an imported value while saved without replacing a newer draft', async () => {
    ok()
    const w = mountRow({ keyName: 'site.title', initialValue: 'Old' })
    const input = w.get('input')
    await input.setValue('Saved')
    await input.trigger('keydown', { key: 'Enter' })
    await flushPromises()

    await w.setProps({ initialValue: 'Imported' })
    expect((input.element as HTMLInputElement).value).toBe('Imported')
    await input.setValue('Newer draft')
    await w.setProps({ initialValue: 'Another import' })
    expect((input.element as HTMLInputElement).value).toBe('Newer draft')
  })
  it('failure keeps the draft, sets aria-invalid, shows the message with Retry, and Retry resends', async () => {
    fail("'site.title': must not be empty"); ok()
    const w = mountRow({ keyName: 'site.title', initialValue: 'Old' })
    const input = w.get('input')
    await input.setValue(''); await input.trigger('keydown', { key: 'Enter' }); await flushPromises()
    expect((input.element as HTMLInputElement).value).toBe('')
    expect(input.attributes('aria-invalid')).toBe('true')
    // The row already names its setting, so the server's own-key prefix goes.
    expect(w.get('[data-description]').text()).toContain(tr('settings.row.notSaved', { message: 'must not be empty' }))
    expect(w.get('[data-description]').text()).not.toContain("'site.title'")
    await w.get('[data-action="retry"]').trigger('click'); await flushPromises()
    expect(patchInstanceSettings).toHaveBeenCalledTimes(2)
    expect(w.attributes('data-state')).toBe('saved')
  })
  it('keeps a message prefix that names a different setting', async () => {
    fail("'site.description': must not be empty")
    const w = mountRow({ keyName: 'site.title', initialValue: 'Old' })
    const input = w.get('input')
    await input.setValue('New'); await input.trigger('keydown', { key: 'Enter' }); await flushPromises()
    expect(w.get('[data-description]').text()).toContain(tr('settings.row.notSaved', { message: "'site.description': must not be empty" }))
  })
  it('Undo restores the previous value', async () => {
    ok(); ok()
    const w = mountRow({ keyName: 'site.title', initialValue: 'Old' })
    const input = w.get('input')
    await input.setValue('New'); await input.trigger('keydown', { key: 'Enter' }); await flushPromises()
    await w.get('[data-action="undo"]').trigger('click'); await flushPromises()
    expect(patchInstanceSettings).toHaveBeenLastCalledWith({ 'site.title': 'Old' })
    expect((input.element as HTMLInputElement).value).toBe('Old')
  })
})

describe('atomic failure', () => {
  it('reverts the switch and shows the message with Retry', async () => {
    fail('the server is not reachable')
    const w = mountRow({ keyName: 'media.convert.webp', initialValue: false })
    await w.get('[role="switch"]').trigger('click'); await flushPromises()
    expect(w.get('[role="switch"]').attributes('aria-checked')).toBe('false')
    expect(w.get('[data-description]').text()).toContain('the server is not reachable')
    expect(w.find('[data-action="retry"]').exists()).toBe(true)
  })
})

describe('a11y and states', () => {
  it('stacks the control when the row container cannot fit two columns', () => {
    const w = mountRow({ keyName: 'site.title', initialValue: 'x' })
    expect(w.find('.setting-row__control').exists()).toBe(true)
    expect(settingRowSource).toMatch(/container-type:\s*inline-size/)
    expect(settingRowSource).toMatch(/@container setting-row \(max-width: 36rem\)[\s\S]*grid-column:\s*1 \/ -1/)
    expect(settingRowSource).toMatch(/@container setting-row \(max-width: 36rem\)[\s\S]*\.setting-row__control\s*\{[^}]*width:\s*100%/)
  })

  it('description is a polite live region and the control points at it', () => {
    const w = mountRow({ keyName: 'site.title', initialValue: 'x' })
    const d = w.get('[data-description]')
    expect(d.attributes('aria-live')).toBe('polite')
    expect(w.get('input').attributes('aria-describedby')).toBe(d.attributes('id'))
  })
  it('disabledReason disables the control and shows the reason', () => {
    const w = mountRow({ keyName: 'media.convert.jxl', initialValue: false, disabledReason: 'Set the policy to Custom to change this.' })
    expect(w.get('[role="switch"]').attributes('disabled')).toBeDefined()
    expect(w.get('[data-description]').text()).toBe('Set the policy to Custom to change this.')
  })
  it('disabled disables a control without replacing its description', () => {
    const w = mountRow({ keyName: 'site.title', initialValue: 'x', disabled: true })
    expect(w.get('input').attributes('disabled')).toBeDefined()
    expect(w.get('[data-description]').text()).toBe('')
  })
  it('busy sets aria-busy on the control and ignores a second click', async () => {
    let resolve!: (v: PatchSettingsResponse) => void
    vi.mocked(patchInstanceSettings).mockReturnValueOnce(new Promise<PatchSettingsResponse>(r => { resolve = r }))
    const w = mountRow({ keyName: 'media.convert.webp', initialValue: false })
    const sw = w.get('[role="switch"]')
    await sw.trigger('click'); await flushPromises()
    expect(sw.attributes('aria-busy')).toBe('true')
    expect(sw.attributes('disabled')).toBeDefined()
    await sw.trigger('click'); await flushPromises()
    expect(patchInstanceSettings).toHaveBeenCalledTimes(1)
    resolve({ values: {}, restart_required: [] })
  })
  it('gives a slot the disabled state and ARIA attributes for its actual control', async () => {
    let resolve!: (v: PatchSettingsResponse) => void
    vi.mocked(patchInstanceSettings).mockReturnValueOnce(new Promise<PatchSettingsResponse>(r => { resolve = r }))
    const w = mountRow({ keyName: 'site.title', initialValue: 'Old' }, {
      default: `<template #default="{ commit, disabled, controlAttrs }"><button data-testid="custom" v-bind="controlAttrs" :disabled="disabled" @click="commit('New')">Save</button></template>`,
    })
    const button = w.get('[data-testid="custom"]')
    expect(button.attributes('aria-describedby')).toBe(w.get('[data-description]').attributes('id'))
    await button.trigger('click'); await flushPromises()
    expect(button.attributes('aria-busy')).toBe('true')
    expect(button.attributes('disabled')).toBeDefined()
    resolve({ values: {}, restart_required: [] })
  })
})

describe('confirm', () => {
  it('confirmWhen opens ConfirmModal; cancel restores; confirm sends', async () => {
    ok()
    const w = mountRow({
      keyName: 'site.default_visibility', initialValue: 'unlisted',
      confirmWhen: (next: unknown) => next === 'public' ? { title: 'Make new posts public', message: 'New posts will be public.' } : null,
    })
    // Manifest order for site.default_visibility is public, unlisted, ''.
    const publicOption = w.findAll('[role="radio"]')[0]!
    await publicOption.trigger('click'); await flushPromises()
    expect(document.body.textContent).toContain('Make new posts public')
    await clickInBody('[data-testid="confirm-modal-cancel"]')
    expect(patchInstanceSettings).not.toHaveBeenCalled()
    expect(w.findAll('[role="radio"]')[1]!.attributes('aria-checked')).toBe('true')
    await publicOption.trigger('click'); await flushPromises()
    await clickInBody('[data-testid="confirm-modal-confirm"]')
    expect(patchInstanceSettings).toHaveBeenCalledWith({ 'site.default_visibility': 'public' })
  })
})

describe('space scope inherit', () => {
  it('derives inheritance from the manifest, displays the instance default, and stores null', async () => {
    vi.mocked(patchSpaceSettings).mockResolvedValue({ values: {}, restart_required: [] })
    // `default_visibility` is a space key with no strings yet, so the row is
    // given its label and description directly.
    const w = mountRow({
      keyName: 'default_visibility', scope: spaceScope('tech'), initialValue: null,
      instanceDefault: 'public',
      label: 'Default visibility', description: 'Visibility given to new posts in this space.',
    })
    expect(w.text()).toContain(tr('settings.row.inherited'))
    expect(w.findAll('[role="radio"]')[0]!.attributes('aria-checked')).toBe('true')
    await w.get('[data-action="override"]').trigger('click'); await flushPromises()
    await w.findAll('[role="radio"]')[1]!.trigger('click'); await flushPromises()
    expect(patchSpaceSettings).toHaveBeenCalledWith('tech', { default_visibility: 'unlisted' })
    expect(w.text()).toContain(tr('settings.row.overridden'))
    await w.get('[data-action="reset"]').trigger('click'); await flushPromises()
    expect(patchSpaceSettings).toHaveBeenLastCalledWith('tech', { default_visibility: null })
  })

  it('names an empty instance default instead of leaving it blank', () => {
    const w = mountRow({
      keyName: 'default_license', scope: spaceScope('tech'), initialValue: null,
      instanceDefault: '', label: 'Default license', description: 'License for new posts.',
    })
    expect(w.get('[data-description]').text()).toContain(tr('settings.row.instanceDefault', { value: 'None' }))
    expect(w.get('[data-description]').text()).toContain('Instance default (None)')
  })

  it('treats an empty string as an explicit override', () => {
    const w = mountRow({
      keyName: 'default_license', scope: spaceScope('tech'), initialValue: '',
      instanceDefault: 'MIT', label: 'Default license', description: 'License for new posts.',
    })
    expect(w.text()).toContain(tr('settings.row.overridden'))
    expect(w.get('input').attributes('disabled')).toBeUndefined()
    expect((w.get('input').element as HTMLInputElement).value).toBe('')
  })

  it('keeps the inherit action available while text success is shown', async () => {
    vi.mocked(patchSpaceSettings).mockResolvedValueOnce({ values: {}, restart_required: [] })
    const w = mountRow({
      keyName: 'default_license', scope: spaceScope('tech'), initialValue: 'MIT',
      instanceDefault: 'MIT', label: 'Default license', description: 'License for new posts.',
    })
    await w.get('input').setValue('Apache-2.0')
    await w.get('input').trigger('keydown', { key: 'Enter' })
    await flushPromises()
    expect(w.attributes('data-state')).toBe('saved')
    expect(w.find('[data-action="reset"]').exists()).toBe(true)
  })
})

describe('space scope override', () => {
  beforeEach(() => {
    vi.mocked(patchSpaceSettings).mockReset()
    vi.mocked(patchSpaceSettings).mockResolvedValue({ values: {}, restart_required: [] })
  })
  const mountInherited = () => mountRow({
    keyName: 'default_visibility', scope: spaceScope('tech'), initialValue: null,
    instanceDefault: 'public', label: 'Default visibility', description: 'Visibility given to new posts in this space.',
  })
  const radios = (w: ReturnType<typeof mountInherited>) => w.findAll('[role="radio"]')

  it('Override shows the inherited value and sends nothing until the first change', async () => {
    const w = mountInherited()
    await w.get('[data-action="override"]').trigger('click'); await flushPromises()
    expect(patchSpaceSettings).not.toHaveBeenCalled()
    expect(radios(w)[0]!.attributes('aria-checked')).toBe('true')
    expect(radios(w)[1]!.attributes('disabled')).toBeUndefined()
    expect(w.text()).toContain(tr('settings.row.inherited'))

    await radios(w)[1]!.trigger('click'); await flushPromises()
    expect(patchSpaceSettings).toHaveBeenCalledTimes(1)
    expect(patchSpaceSettings).toHaveBeenCalledWith('tech', { default_visibility: 'unlisted' })
    expect(w.text()).toContain(tr('settings.row.overridden'))
    expect(w.find('[data-action="reset"]').exists()).toBe(true)
  })

  it('Cancel returns to inherited without a request', async () => {
    const w = mountInherited()
    await w.get('[data-action="override"]').trigger('click'); await flushPromises()
    await w.get('[data-action="cancel"]').trigger('click'); await flushPromises()
    expect(patchSpaceSettings).not.toHaveBeenCalled()
    expect(radios(w)[1]!.attributes('disabled')).toBeDefined()
    expect(w.find('[data-action="override"]').exists()).toBe(true)
  })

  it('Escape returns to inherited without a request', async () => {
    const w = mountInherited()
    await w.get('[data-action="override"]').trigger('click'); await flushPromises()
    await radios(w)[0]!.trigger('keydown', { key: 'Escape' }); await flushPromises()
    expect(patchSpaceSettings).not.toHaveBeenCalled()
    expect(radios(w)[1]!.attributes('disabled')).toBeDefined()
    expect(w.find('[data-action="override"]').exists()).toBe(true)
  })

  it('keeps a text override draft out of the request until it is committed', async () => {
    const w = mountRow({
      keyName: 'default_license', scope: spaceScope('tech'), initialValue: null,
      instanceDefault: 'MIT', label: 'Default license', description: 'License for new posts.',
    })
    await w.get('[data-action="override"]').trigger('click'); await flushPromises()
    const input = w.get('input')
    expect(input.attributes('disabled')).toBeUndefined()
    expect((input.element as HTMLInputElement).value).toBe('MIT')
    await input.trigger('blur'); await flushPromises()
    expect(patchSpaceSettings).not.toHaveBeenCalled()

    await input.setValue('Apache-2.0')
    const cancel = w.get('[data-action="cancel"]')
    // Pressing Cancel must not move focus out of the field, or the blur
    // would save the draft before the click cancels it.
    const press = new MouseEvent('mousedown', { bubbles: true, cancelable: true })
    cancel.element.dispatchEvent(press)
    expect(press.defaultPrevented).toBe(true)
    await cancel.trigger('click'); await flushPromises()
    expect(patchSpaceSettings).not.toHaveBeenCalled()
    expect((input.element as HTMLInputElement).value).toBe('MIT')
    expect(input.attributes('disabled')).toBeDefined()
  })
})

describe('permission revoked while a row is open', () => {
  it('blocks an unsaved draft and a retained slot callback once disabled', async () => {
    const w = mountRow({ keyName: 'site.title', initialValue: 'Old' }, {
      default: `<template #default="{ commit }"><button data-testid="late" @click="commit('New')">Save</button></template>`,
    })
    await w.setProps({ disabled: true })
    await w.get('[data-testid="late"]').trigger('click')
    await flushPromises()
    expect(patchInstanceSettings).not.toHaveBeenCalled()
  })
  it('prevents Undo from writing after permission is revoked', async () => {
    ok()
    const w = mountRow({ keyName: 'site.title', initialValue: 'Old' })
    await w.get('input').setValue('New')
    await w.get('input').trigger('keydown', { key: 'Enter' })
    await flushPromises()
    await w.setProps({ disabled: true })
    const undo = w.find('[data-action="undo"]')
    if (undo.exists()) await undo.trigger('click')
    await flushPromises()
    expect(patchInstanceSettings).toHaveBeenCalledTimes(1)
  })
})
