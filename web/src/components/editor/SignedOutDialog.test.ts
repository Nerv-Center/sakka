/** SignedOutDialog: who to sign in as, what the server does not have yet, and the ways to keep the text. */
import { afterEach, expect, it, vi } from 'vitest'
import { flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import { formatTime } from '../../utils/time-format'
import SignedOutDialog from './SignedOutDialog.vue'

const name = 'Margarethe Alexandra Lindqvist-Oyelaran von Hohenberg-Castellane'
const username = 'margarethe_alexandra_lindqvist_oyelaran_von_hohenberg_castellane'
const saved = 'The boats came in before six.\n\nBy seven the hall was full.'
const typed = 'The boats came in before six.\n\nBy seven the auction hall was full. Cod went first.'
const savedAt = 1_763_649_120, copiedAt = 1_763_650_260_000
type Props = InstanceType<typeof SignedOutDialog>['$props']
const wrappers: VueWrapper[] = []
afterEach(() => { wrappers.splice(0).forEach(wrapper => wrapper.unmount()); document.body.innerHTML = ''; vi.restoreAllMocks(); vi.unstubAllGlobals() })
function mountDialog(props: Partial<Props> = {}) {
  const wrapper = mount(SignedOutDialog, { props: { reason: 'user_changed', account: { name, username }, other: { name: 'Jonas Berg', username: 'jberg' }, before: saved, after: typed,
    unsaved: true, savedAt, neverSaved: false, copy: { at: copiedAt }, fileName: 'north-harbour.typ', ...props } as Props,
    global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })] }, attachTo: document.body })
  wrappers.push(wrapper)
  return wrapper
}
const text = (wrapper: VueWrapper, selector: string) => wrapper.findAll(selector).map(found => found.text())
const button = (wrapper: VueWrapper, label: string) => wrapper.findAll('button').find(found => found.text() === label)!

it('names who is signed in now and who to sign in as, with the words, browser copy and changes not saved', () => {
  const wrapper = mountDialog()
  expect(wrapper.get('h2').text()).toBe('Another user is signed in')
  expect(wrapper.get('[role="dialog"], dialog').attributes('aria-labelledby')).toBe(wrapper.get('h2').attributes('id'))
  expect(wrapper.get('.signed-out-eyebrow').text()).toBe('Not saved')
  expect(text(wrapper, '.signed-out-account .face')).toEqual(['J', 'M'])
  expect(text(wrapper, '.signed-out-account .who')).toEqual([`Signed in nowJonas Berg@jberg`, `Sign in as${name}@${username}`])
  expect(text(wrapper, '.signed-out-figures > div')).toEqual(['Not saved+4words', `Copy in this browser${formatTime(copiedAt / 1000, 'en')}`])
  expect(wrapper.get('.signed-out-changes').text()).toBe(`Changessince ${formatTime(savedAt, 'en')}`)
  expect(text(wrapper, '.diff-line.added .diff-text')).toEqual(['By seven the auction hall was full. Cod went first.'])
  expect(text(wrapper, '.diff-line.removed .diff-text')).toEqual(['By seven the hall was full.'])
})

it('shows the words removed as well as added', () => {
  const wrapper = mountDialog({ after: 'The ships came in at six.\n\nBy seven the hall was full.' })
  expect(wrapper.get('.signed-out-figures dd').text()).toBe('+2−2words')
})

it('leaves out who is signed in now until it is known, and for an ended session', () => {
  expect(text(mountDialog({ other: null }), '.signed-out-account .caption')).toEqual(['Sign in as'])
  const ended = mountDialog({ reason: 'signed_out' })
  expect(ended.get('h2').text()).toBe('You are signed out')
  expect(text(ended, '.signed-out-account .caption')).toEqual(['Sign in as'])
})

it('shows the whole text of a post never saved as added, with no browser copy', () => {
  const wrapper = mountDialog({ reason: 'signed_out', before: '', after: typed, savedAt: null, neverSaved: true, copy: 'none' })
  expect(text(wrapper, '.signed-out-figures > div')).toEqual(['Not saved+16words', 'Copy in this browserNone'])
  expect(wrapper.get('.signed-out-figures > div:last-child').classes()).toContain('missing')
  expect(wrapper.get('.signed-out-changes').text()).toBe('ChangesNot saved yet')
  expect(wrapper.findAll('.diff-line').every(line => line.classes().includes('added'))).toBe(true)
})

it('says a copy kept only in this tab apart from no copy', () => {
  const wrapper = mountDialog({ copy: 'tab_only' })
  expect(wrapper.get('.signed-out-figures > div:last-child').text()).toBe('Copy in this browserOnly in this tab')
  expect(wrapper.get('.signed-out-figures > div:last-child').classes()).not.toContain('missing')
})

it('says every change is saved instead of showing figures and changes', () => {
  const wrapper = mountDialog({ unsaved: false, before: typed })
  expect(wrapper.find('.signed-out-eyebrow').exists()).toBe(false)
  expect(wrapper.find('.signed-out-figures').exists()).toBe(false)
  expect(wrapper.find('.diff-unified').exists()).toBe(false)
  expect(wrapper.get('.signed-out-saved').text()).toBe('All changes are saved.')
})

it('downloads the text in this tab under the post address', async () => {
  const saves: { name: string; text: Promise<string> }[] = []
  vi.spyOn(URL, 'createObjectURL').mockImplementation(blob => { saves.push({ name: '', text: (blob as Blob).text() }); return 'blob:copy' })
  vi.spyOn(URL, 'revokeObjectURL').mockImplementation(() => {})
  vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(function (this: HTMLAnchorElement) { saves.at(-1)!.name = this.download })
  const wrapper = mountDialog()
  await button(wrapper, 'Download').trigger('click')
  expect(saves.map(save => save.name)).toEqual(['north-harbour.typ'])
  expect(await saves[0]!.text).toBe(typed)
})

it('copies the text in this tab and says whether it was copied', async () => {
  const writeText = vi.fn(async (_: string) => {})
  vi.stubGlobal('navigator', { ...navigator, clipboard: { writeText } })
  const wrapper = mountDialog()
  await button(wrapper, 'Copy text').trigger('click'); await flushPromises()
  expect(writeText).toHaveBeenCalledExactlyOnceWith(typed)
  expect(button(wrapper, 'Copied')).toBeDefined()
  // A new text can be copied again.
  await wrapper.setProps({ after: `${typed} More.` })
  writeText.mockRejectedValueOnce(new DOMException('Denied', 'NotAllowedError'))
  await button(wrapper, 'Copy text').trigger('click'); await flushPromises()
  expect(button(wrapper, 'Not copied')).toBeDefined()
})

it('closes on Keep writing, the close button and Escape, and asks to sign in on Sign in', async () => {
  const wrapper = mountDialog()
  await button(wrapper, 'Keep writing').trigger('click')
  await wrapper.get('button[aria-label="Close signed-out message"]').trigger('click')
  wrapper.get('dialog').element.dispatchEvent(new Event('cancel', { cancelable: true }))
  expect(wrapper.emitted('close')).toHaveLength(3)
  await button(wrapper, 'Sign in').trigger('click')
  expect(wrapper.emitted('signIn')).toHaveLength(1)
})
