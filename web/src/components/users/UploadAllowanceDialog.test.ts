import { config, enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import type { UploadAllowance, UserEntry } from '@/api/types'
import { dialogCall, fakeUseDialog } from '../../../test/fake-use-dialog'
import { installPopoverPolyfill } from '../../../test/popover-polyfill'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]

vi.mock('@/api/users', () => ({
  updateUploadAllowance: vi.fn(),
}))
const useDialog = vi.hoisted(() => vi.fn())
// The size input's unit select is the real combobox, which needs the popover API happy-dom lacks.
vi.mock('mood-web/vue', async importOriginal => ({ ...(await importOriginal<typeof import('mood-web/vue')>()), useDialog }))
let removePolyfill = () => {}
beforeAll(() => { removePolyfill = installPopoverPolyfill() })
afterAll(() => removePolyfill())

import { updateUploadAllowance } from '@/api/users'
import UploadAllowanceDialog from './UploadAllowanceDialog.vue'

const MB = 1024 ** 2
const GB = 1024 ** 3

const update = vi.mocked(updateUploadAllowance)

enableAutoUnmount(afterEach)
beforeEach(() => {
  update.mockReset()
  useDialog.mockReset()
  useDialog.mockImplementation(fakeUseDialog(vi.fn()))
  document.body.innerHTML = ''
})

function user(allowance: UploadAllowance = { kind: 'default', bytes: null }): UserEntry {
  return {
    id: 7,
    username: 'mira',
    display_name: 'Mira Okafor',
    email: 'mira@example.com',
    role: 'user',
    providers: [],
    created_at: 1_760_000_000,
    updated_at: 1_760_000_000,
    upload_used_bytes: 1.2 * GB,
    upload_allowance: allowance,
  } as UserEntry
}

function open(u = user(), defaultAllowanceBytes: number | null = 2 * GB) {
  const wrapper = mount(UploadAllowanceDialog, {
    props: { user: u, defaultAllowanceBytes },
    attachTo: document.body,
  })
  return wrapper
}

const dialog = () => document.querySelector('dialog') as HTMLElement
const radios = () => Array.from(dialog().querySelectorAll<HTMLInputElement>('input[type="radio"]'))
const radioLabels = () => radios().map(r => r.closest('label')!.textContent!.trim())
const sizeInput = () => dialog().querySelector<HTMLInputElement>('input[aria-label="Custom size"]')!
const button = (text: string) => Array.from(dialog().querySelectorAll('button')).find(b => b.textContent!.trim() === text)!

async function choose(label: string) {
  const radio = radios().find(r => r.closest('label')!.textContent!.trim() === label)!
  radio.checked = true
  radio.dispatchEvent(new Event('change'))
  await flushPromises()
}

async function type(value: string) {
  const input = sizeInput()
  input.value = value
  input.dispatchEvent(new Event('input'))
  // A click on Save blurs the input first, which fires change.
  input.dispatchEvent(new Event('change'))
  await flushPromises()
}

async function save() {
  button('Save').click()
  await flushPromises()
}

describe('UploadAllowanceDialog', () => {
  it('names the account and its usage', () => {
    open()
    expect(dialog().textContent).toContain('Upload allowance for mira')
    expect(dialog().textContent).toContain('Uses 1.2 GB')
  })

  it('groups the choices in a fieldset named by a hidden legend', () => {
    open()
    const fieldset = dialog().querySelector('fieldset')!
    expect(fieldset).not.toBeNull()
    expect(radios().every(r => fieldset.contains(r))).toBe(true)
    const legend = fieldset.querySelector('legend')!
    expect(legend.textContent!.trim()).toBe('Upload allowance for mira')
    expect(legend.classList.contains('sr-only')).toBe(true)
  })

  it('offers Default with the site default, No limit and Custom', () => {
    open()
    expect(radioLabels()).toEqual(['Default (2.0 GB)', 'No limit', 'Custom'])
  })

  it('reads Default (No limit) when the site has no default allowance', () => {
    open(user(), null)
    expect(radioLabels()[0]).toBe('Default (No limit)')
  })

  it('selects the stored choice and enables the size input only for Custom', async () => {
    open()
    expect(radios()[0]!.checked).toBe(true)
    expect(sizeInput().disabled).toBe(true)
    await choose('Custom')
    expect(sizeInput().disabled).toBe(false)
    await choose('No limit')
    expect(sizeInput().disabled).toBe(true)
  })

  it('opens on Custom with the stored size for an account allowance', () => {
    open(user({ kind: 'bytes', bytes: 3 * GB }))
    expect(radios()[2]!.checked).toBe(true)
    expect(sizeInput().disabled).toBe(false)
    expect(sizeInput().value).toBe('3')
  })

  it('keeps the dialog open and asks for at least 1 MB below 1 MB', async () => {
    const wrapper = open()
    await choose('Custom')
    await type('0')
    await save()
    expect(update).not.toHaveBeenCalled()
    expect(dialog().textContent).toContain('Enter at least 1 MB.')
    expect(sizeInput().getAttribute('aria-invalid')).toBe('true')
    expect(wrapper.emitted('saved')).toBeUndefined()
    expect(wrapper.emitted('close')).toBeUndefined()
  })

  it('type abc, Save does not send the previous value', async () => {
    const wrapper = open(user({ kind: 'bytes', bytes: 5 * MB }))
    const input = sizeInput()
    Object.defineProperty(input, 'validity', { value: { badInput: true }, configurable: true })
    await type('')
    await save()
    expect(update).not.toHaveBeenCalled()
    expect(dialog().textContent).toContain('Enter at least 1 MB.')
    expect(sizeInput().getAttribute('aria-invalid')).toBe('true')
    expect(wrapper.emitted('saved')).toBeUndefined()
  })

  it('does not send a positive size that rounds to 0 bytes', async () => {
    open(user({ kind: 'bytes', bytes: 5 * MB }))
    await type('0.0000001')
    await save()
    expect(update).not.toHaveBeenCalled()
    expect(dialog().textContent).toContain('Enter at least 1 MB.')
  })

  it('asks for at least 1 MB when Custom is saved empty', async () => {
    open()
    await choose('Custom')
    await save()
    expect(update).not.toHaveBeenCalled()
    expect(dialog().textContent).toContain('Enter at least 1 MB.')
  })

  it('saves the typed custom size in bytes', async () => {
    const saved: UploadAllowance = { kind: 'bytes', bytes: 500 * MB }
    update.mockResolvedValue(saved)
    const wrapper = open()
    await choose('Custom')
    await type('500')
    await save()
    expect(update).toHaveBeenCalledWith(7, 500 * MB)
    expect(wrapper.emitted('saved')).toEqual([[saved]])
  })

  it.each([
    ['Default', 'default', { kind: 'default', bytes: null }],
    ['No limit', 'none', { kind: 'none', bytes: null }],
  ] as const)('saves %s as %s', async (label, sent, saved) => {
    update.mockResolvedValue(saved)
    const wrapper = open(user({ kind: 'bytes', bytes: 3 * GB }))
    await choose(label === 'Default' ? 'Default (2.0 GB)' : label)
    await save()
    expect(update).toHaveBeenCalledWith(7, sent)
    expect(wrapper.emitted('saved')).toEqual([[saved]])
  })

  it('shows the server message and stays open when the server refuses', async () => {
    update.mockRejectedValue(new Error('Allowance is too large.'))
    const wrapper = open()
    await choose('Custom')
    await type('9000')
    await save()
    expect(dialog().textContent).toContain('Allowance is too large.')
    expect(wrapper.emitted('saved')).toBeUndefined()
  })

  it('shows a server error for Custom under the size input', async () => {
    update.mockRejectedValue(new Error('Allowance is too large.'))
    open()
    await choose('Custom')
    await type('9000')
    await save()
    const alert = dialog().querySelector<HTMLElement>('[role="alert"]')!
    expect(sizeInput().getAttribute('aria-describedby')).toBe(alert.id)
    expect(sizeInput().getAttribute('aria-invalid')).toBe('true')
    expect(dialog().querySelector('fieldset')!.hasAttribute('aria-describedby')).toBe(false)
  })

  it.each(['No limit', 'Default (2.0 GB)'])('shows a server error for %s under the radio group', async (label) => {
    update.mockRejectedValue(new Error('Could not save.'))
    open(user({ kind: 'bytes', bytes: 3 * GB }))
    await choose(label)
    await save()
    const alert = dialog().querySelector<HTMLElement>('[role="alert"]')!
    expect(alert.textContent).toContain('Could not save.')
    const fieldset = dialog().querySelector('fieldset')!
    expect(alert.previousElementSibling).toBe(fieldset)
    expect(fieldset.getAttribute('aria-describedby')).toBe(alert.id)
    expect(alert.classList.contains('ml-6')).toBe(false)
    expect(sizeInput().hasAttribute('aria-describedby')).toBe(false)
    expect(sizeInput().hasAttribute('aria-invalid')).toBe(false)
  })

  it('stays open on Escape while a save is in flight', async () => {
    let resolve!: (a: UploadAllowance) => void
    update.mockReturnValue(new Promise<UploadAllowance>(r => { resolve = r }))
    const wrapper = open()
    await choose('No limit')
    expect(dialogCall(useDialog).options().dismissible).toBe(true)
    button('Save').click()
    await flushPromises()
    expect(dialogCall(useDialog).options().dismissible).toBe(false)
    resolve({ kind: 'none', bytes: null })
    await flushPromises()
    expect(wrapper.emitted('saved')).toEqual([[{ kind: 'none', bytes: null }]])
    expect(dialogCall(useDialog).options().dismissible).toBe(true)
  })

  it('closes on Escape', async () => {
    const wrapper = open()
    dialogCall(useDialog).options().onRequestClose?.('escape')
    await flushPromises()
    expect(wrapper.emitted('close')).toHaveLength(1)
    expect(update).not.toHaveBeenCalled()
  })

  it('closes on Cancel without saving', async () => {
    const wrapper = open()
    button('Cancel').click()
    await flushPromises()
    expect(wrapper.emitted('close')).toHaveLength(1)
    expect(update).not.toHaveBeenCalled()
  })
})
