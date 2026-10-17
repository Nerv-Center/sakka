import { afterEach, describe, expect, it } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import PreviewToolbar from './PreviewToolbar.vue'

const i18n = createI18n({ legacy: false, locale: 'en', messages: { en } })
enableAutoUnmount(afterEach)

function render() {
  return mount(PreviewToolbar, {
    attachTo: document.body,
    props: { mode: 'browse', locked: false, status: 'ok' },
    global: { plugins: [i18n] },
  })
}

describe('PreviewToolbar', () => {
  it('keeps editing controls but omits the split lock for a full-width preview', async () => {
    const w = render()
    await w.setProps({ showSplitLock: false })
    expect(w.find('button[aria-label="Lock split ratio"]').exists()).toBe(false)
    await w.get('button[aria-label="Edit elements"]').trigger('click')
    expect(w.emitted('mode')).toEqual([['block']])
    expect(w.find('button[aria-label="Focus preview"]').exists()).toBe(true)
  })
  it('announces the selected interaction without treating focus as a toggle', async () => {
    const w = render()
    const pan = w.get('button[aria-label="Pan"]')
    const edit = w.get('button[aria-label="Edit elements"]')
    expect(pan.attributes('aria-pressed')).toBe('false')
    expect(edit.attributes('aria-pressed')).toBe('false')
    await pan.trigger('click')
    expect(w.emitted('mode')).toEqual([['pan']])
    await w.setProps({ mode: 'pan' })
    expect(pan.attributes('aria-pressed')).toBe('true')
    await edit.trigger('click')
    expect(w.emitted('mode')?.[1]).toEqual(['block'])
    await w.setProps({ mode: 'block' })
    expect(pan.attributes('aria-pressed')).toBe('false')
    expect(edit.attributes('aria-pressed')).toBe('true')
    expect(w.get('button[aria-label="Focus preview"]').attributes('aria-pressed')).toBeUndefined()
  })

  it('keeps lock state and its group hint in sync', async () => {
    const w = render()
    const lock = w.get('button[aria-label="Lock split ratio"]')
    await lock.trigger('click')
    expect(w.emitted('toggle-lock')).toHaveLength(1)
    await w.setProps({ locked: true })
    const unlock = w.get('button[aria-label="Unlock split ratio"]')
    expect(unlock.attributes('aria-pressed')).toBe('true')
    ;(unlock.element as HTMLButtonElement).focus()
    await flushPromises()
    expect(document.body.querySelector('[role="tooltip"]')?.textContent).toBe('View: Unlock split ratio')
  })

  it('reports compilation and failure without hiding the controls', async () => {
    const w = render()
    await w.setProps({ status: 'compiling' })
    expect(w.get('[role="status"]').text()).toBe('Compiling...')
    expect(w.findAll('button')).toHaveLength(4)
    await w.setProps({ status: 'error' })
    expect(w.get('[role="status"]').text()).toBe('Preview error')
    await w.get('button[aria-label="Focus preview"]').trigger('click')
    expect(w.emitted('focus')).toHaveLength(1)
  })
})
