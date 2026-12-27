import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/messages'
import type { SpaceInfo } from '@/api/types'
import { getSettings, getSpaceScopedSettings, patchSpaceSettings } from '@/api/client'
import SettingsSurface from './SettingsSurface.vue'

vi.mock('@/api/client', () => ({
  getSettings: vi.fn(), getSpaceScopedSettings: vi.fn(), patchSpaceSettings: vi.fn(),
  patchInstanceSettings: vi.fn(), patchUserSettings: vi.fn(), triggerBuild: vi.fn(async () => ({})),
  lastRestartRequired: { value: [] },
}))
enableAutoUnmount(afterEach)

const SPACE = { slug: 'tech', name: 'Tech', space_type: 'blog', visibility: 'private' } as SpaceInfo
/** What the server has: the space's visibility, its private files, and how many of them a save cannot make public. */
let stored: { visibility: string; files: number; stuck: number }
const NO_CHANGE = { leaves_s3: false, private_uploads_refused: false, s3_files: 0 }
const answer = (private_files?: number) =>
  ({ values: { name: 'Tech', visibility: stored.visibility }, private_change: NO_CHANGE, private_files })

beforeEach(() => {
  vi.resetAllMocks()
  vi.mocked(getSettings).mockResolvedValue({ config: {}, themes: [], runtime_settings: {} } as never)
  stored = { visibility: 'private', files: 3, stuck: 0 }
  vi.mocked(getSpaceScopedSettings).mockImplementation(async () => answer(stored.files))
  vi.mocked(patchSpaceSettings).mockImplementation(async (_, patch, options) => {
    stored.visibility = String(patch.visibility)
    if (!options?.makeFilesPublic) return answer()
    stored.files = stored.stuck
    return answer(stored.stuck)
  })
})

async function open() {
  const wrapper = mount(SettingsSurface, {
    props: { scope: SPACE, area: 'settings' },
    global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })] },
  })
  await flushPromises()
  const row = wrapper.get('[data-setting-id="visibility"]')
  const radios = () => row.findAll('[role="radio"]')
  return {
    wrapper,
    row,
    picked: () => radios().find(radio => radio.attributes('aria-checked') === 'true')!.text(),
    pick: async (name: string) => {
      await radios().find(radio => radio.text() === name)!.trigger('click')
      await flushPromises()
    },
  }
}

const inBody = <T extends Element>(selector: string) => document.body.querySelector<T>(selector)
const checkbox = () => inBody<HTMLInputElement>('[data-testid="confirm-choice"]')
/** The title, the lines and the confirming button of the dialog. */
const texts = () => [...document.body.querySelectorAll('dialog h2, dialog p, dialog label, [data-testid="confirm-modal-confirm"]')]
  .map(element => element.textContent!.trim())
async function click(selector: string) {
  inBody<HTMLElement>(selector)!.click()
  await flushPromises()
}

describe('SettingsSurface, taking a space out of private', () => {
  it.each([
    ['Public', 1284, 'Make this space public?', 'Make public', '1,284 files in this space are private.', 'Make these files public too',
      'Visitors see missing images in posts that use them.', 'Anyone with the link can open them, including files no post uses.'],
    ['Unlisted', 1, 'Make this space unlisted?', 'Make unlisted', '1 file in this space is private.', 'Make this file public too',
      'Visitors see a missing image in posts that use it.', 'Anyone with the link can open it.'],
  ])('asks about the private files: %s, %i', async (option, count, title, confirm, line, label, unticked, ticked) => {
    stored.files = count
    const { pick } = await open()
    await pick(option)
    expect(texts()).toEqual([title, line, label, unticked, confirm])
    expect(checkbox()!.checked).toBe(false)
    expect(patchSpaceSettings).not.toHaveBeenCalled()

    await click('[data-testid="confirm-choice"]')
    expect(texts()).toEqual([title, line, label, ticked, confirm])
  })

  it('leaves the files private while the checkbox is empty', async () => {
    const { pick, picked } = await open()
    await pick('Public')
    await click('[data-testid="confirm-modal-confirm"]')
    expect(vi.mocked(patchSpaceSettings).mock.calls).toEqual([['tech', { visibility: 'public' }]])
    expect(picked()).toBe('Public')
  })

  it('makes the files public in the same save when it is ticked', async () => {
    const { wrapper, pick, picked } = await open()
    await pick('Unlisted')
    await click('[data-testid="confirm-choice"]')
    await click('[data-testid="confirm-modal-confirm"]')
    expect(vi.mocked(patchSpaceSettings).mock.calls)
      .toEqual([['tech', { visibility: 'unlisted' }, { makeFilesPublic: true }]])
    expect(picked()).toBe('Unlisted')
    expect(wrapper.text()).not.toContain('still private')
  })

  it.each([
    [1, '1 file is still private. Make it public on the Media page.'],
    [2, '2 files are still private. Make them public on the Media page.'],
  ])('says how many files stayed private: %i', async (left, message) => {
    stored.stuck = left
    const { wrapper, pick } = await open()
    await pick('Public')
    await click('[data-testid="confirm-choice"]')
    await click('[data-testid="confirm-modal-confirm"]')
    expect(wrapper.get('[role="status"]').text()).toContain(message)
  })

  it('takes the message away when the visibility changes again', async () => {
    stored.stuck = 2
    const { wrapper, pick } = await open()
    await pick('Public')
    await click('[data-testid="confirm-choice"]')
    await click('[data-testid="confirm-modal-confirm"]')
    expect(wrapper.text()).toContain('2 files are still private.')
    await pick('Unlisted')
    expect(inBody('dialog')).toBeNull()
    expect(wrapper.text()).not.toContain('still private')
  })

  it('asks when another administrator made the space private after the page was opened', async () => {
    stored.visibility = 'unlisted'
    const { pick, picked } = await open()
    stored.visibility = 'private'
    await pick('Public')
    expect(texts()).toContain('3 files in this space are private.')
    await click('[data-testid="confirm-modal-cancel"]')
    expect(picked()).toBe('Private')
    expect(patchSpaceSettings).not.toHaveBeenCalled()
  })

  it('starts with an empty checkbox again after Cancel', async () => {
    const { pick, picked } = await open()
    await pick('Public')
    await click('[data-testid="confirm-choice"]')
    await click('[data-testid="confirm-modal-cancel"]')
    expect(picked()).toBe('Private')
    expect(patchSpaceSettings).not.toHaveBeenCalled()
    await pick('Public')
    expect(checkbox()!.checked).toBe(false)
  })

  it('saves at once when the space has no private files', async () => {
    stored.files = 0
    const { pick, picked } = await open()
    await pick('Public')
    expect(inBody('dialog')).toBeNull()
    expect(vi.mocked(patchSpaceSettings).mock.calls).toEqual([['tech', { visibility: 'public' }]])
    expect(picked()).toBe('Public')
  })

  it('saves nothing when the files cannot be read', async () => {
    const { row, pick, picked } = await open()
    vi.mocked(getSpaceScopedSettings).mockResolvedValueOnce(answer())
    await pick('Public')
    expect(row.text()).toContain('Could not load settings. Reload the page to try again.')
    expect(picked()).toBe('Private')
    expect(patchSpaceSettings).not.toHaveBeenCalled()
  })
})
