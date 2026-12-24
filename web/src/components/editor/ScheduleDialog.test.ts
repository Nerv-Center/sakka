/** The Schedule dialog takes only a time that has not passed, as the server does. */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import ScheduleDialog from './ScheduleDialog.vue'

enableAutoUnmount(afterEach)
beforeEach(() => { vi.useFakeTimers() })
afterEach(() => { vi.useRealTimers(); vi.unstubAllEnvs() })

const PASSED = 'This time has passed. Choose a later time.'

/** The dialog at the instant `now`, with `time` in its field. */
async function open(now: string, time = '') {
  vi.setSystemTime(new Date(now))
  const wrapper = mount(ScheduleDialog, {
    attachTo: document.body,
    props: { kind: 'article' as const, postTitle: 'Due', space: 'Blog', visibility: 'public', busy: false, modelValue: time,
      'onUpdate:modelValue': (value: string) => wrapper.setProps({ modelValue: value }) },
    global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })] },
  })
  await flushPromises()
  const field = wrapper.get<HTMLInputElement>('input[type="datetime-local"]')
  const button = wrapper.findAll<HTMLButtonElement>('button').find(item => item.text() === 'Schedule')!
  /** Whether the button is off, the text under the field, and what the field says about itself. */
  const shown = () => {
    const described = field.attributes('aria-describedby')
    const text = described ? document.getElementById(described)?.textContent : undefined
    expect(wrapper.text().includes(PASSED)).toBe(text === PASSED)
    return [button.element.disabled, text ?? null, field.attributes('aria-invalid') ?? null]
  }
  return { wrapper, field, button, shown }
}
const REFUSED = [true, PASSED, 'true'], TAKEN = [false, null, null], EMPTY = [true, null, null]
/** A local time field value `minutes` after `now`. */
function field(now: string, minutes: number) {
  const time = new Date(Date.parse(now) + minutes * 60_000)
  const pad = (n: number) => String(n).padStart(2, '0')
  return `${time.getFullYear()}-${pad(time.getMonth() + 1)}-${pad(time.getDate())}T${pad(time.getHours())}:${pad(time.getMinutes())}`
}
const NOW = '2027-03-10T12:00:30Z'

describe('the time in the Schedule dialog', () => {
  it.each([
    ['a day ago', -1440, REFUSED], ['the current minute', 0, REFUSED], ['the next minute', 1, TAKEN], ['tomorrow', 1440, TAKEN],
  ])('%s', async (_, minutes, expected) => {
    const page = await open(NOW, field(NOW, minutes))
    expect(page.shown()).toEqual(expected)
  })

  it('leaves the button off without a text while the field is empty', async () => {
    const page = await open(NOW)
    expect(page.shown()).toEqual(EMPTY)
    await page.field.setValue(field(NOW, -5))
    expect(page.shown()).toEqual(REFUSED)
    await page.field.setValue('')
    expect(page.shown()).toEqual(EMPTY)
  })

  it('is refused once it passes while the dialog is open', async () => {
    const page = await open(NOW, field(NOW, 2))
    await vi.advanceTimersByTimeAsync(89_000)
    expect(page.shown()).toEqual(TAKEN)
    await vi.advanceTimersByTimeAsync(1_000)
    expect(page.shown()).toEqual(REFUSED)
    await page.field.setValue(field(NOW, 60))
    expect(page.shown()).toEqual(TAKEN)
  })

  it('leaves no timer behind when the dialog closes', async () => {
    const before = vi.getTimerCount()
    const page = await open(NOW, field(NOW, 60))
    expect(vi.getTimerCount()).toBeGreaterThan(before)
    page.wrapper.unmount()
    expect(vi.getTimerCount()).toBe(before)
  })

  it('cannot be sent with Enter once it has passed', async () => {
    const page = await open(NOW, field(NOW, -5))
    await page.field.trigger('keydown', { key: 'Enter' })
    await page.field.trigger('keyup', { key: 'Enter' })
    await page.button.trigger('click')
    expect(page.wrapper.emitted('schedule')).toBeUndefined()
  })

  // Paris is one or two hours ahead of UTC, and on 2026-10-25 its clocks go from 03:00 back to 02:00. The hosts
  // send what `new Date` makes of the field, which for a repeated time is its first pass.
  it.each([
    ['before the first pass of the time', '2026-10-25T00:15:00Z', '2026-10-25T02:30', TAKEN],
    ['after the first pass of the time', '2026-10-25T00:45:00Z', '2026-10-25T02:30', REFUSED],
    ['in the repeated hour, before the clock shows the time again', '2026-10-25T01:15:00Z', '2026-10-25T02:30', REFUSED],
    ['after the repeated hour', '2026-10-25T01:15:00Z', '2026-10-25T03:00', TAKEN],
    ['where the local time is ahead of the time in UTC', '2027-03-10T12:00:00Z', '2027-03-10T12:30', REFUSED],
  ])('compares the local time of another time zone %s', async (_, now, time, expected) => {
    vi.stubEnv('TZ', 'Europe/Paris')
    const page = await open(now, time)
    expect(page.shown()).toEqual(expected)
  })
})
