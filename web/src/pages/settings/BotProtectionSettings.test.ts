import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { RouterLinkStub } from '@vue/test-utils'
import en from '@/i18n/locales/en.json'
vi.mock('@/api/client', () => ({
  getInstanceSettings: vi.fn(), patchInstanceSettings: vi.fn(), patchUserSettings: vi.fn(), patchSpaceSettings: vi.fn(),
  listHoneypot: vi.fn(), getRobotsPreview: vi.fn(), getCrawlerObservationStatus: vi.fn(), verifyCanary: vi.fn(),
  triggerBuild: vi.fn(), lastRestartRequired: { value: [] },
}))
import { getInstanceSettings, patchInstanceSettings, listHoneypot, getRobotsPreview, getCrawlerObservationStatus } from '@/api/client'
import BotProtectionSettings from './BotProtectionSettings.vue'
const presets = {
  open: { seo_index: true, ai_robots: false, ai_403: false, ai_x_robots: false, honeypot: false, tarpit: false },
  standard: { seo_index: true, ai_robots: true, ai_403: false, ai_x_robots: true, honeypot: false, tarpit: false },
  restrictive: { seo_index: true, ai_robots: true, ai_403: true, ai_x_robots: true, honeypot: true, tarpit: false },
  lockdown: { seo_index: false, ai_robots: true, ai_403: true, ai_x_robots: true, honeypot: true, tarpit: true },
}
let values: Record<string, unknown>
let wrapper: VueWrapper
const mountPage = () => wrapper = mount(BotProtectionSettings, {global: {
  plugins: [createI18n({legacy:false,locale:'en',messages:{en}})], stubs:{RouterLink:RouterLinkStub},
}})
const row = (key: string) => wrapper.get(`[data-setting-id="crawler.${key}"]`)
const select = async (policy: string) => { await wrapper.get(`[data-testid="radio-card-${policy}"]`).trigger('change'); await flushPromises() }
const radio = (policy: string) => wrapper.get<HTMLInputElement>(`[data-testid="radio-card-${policy}"]`)
// setValue checks the radio before its change event, as a click does in a browser.
const choose = async (policy: string) => { await radio(policy).setValue(true); await flushPromises() }
const searchSwitch = () => row('seo_index').get('[role="switch"]')
const SEARCH_WARNING = 'Known search crawlers cannot access pages, and indexing is disallowed. This can remove the site from search results.'
// ConfirmModal teleports to <body>, outside the page's root node.
const dialog = () => document.querySelector<HTMLElement>('[role="dialog"]')
function dialogPart(testId: string) {
  const part = dialog()?.querySelector<HTMLElement>(`[data-testid="${testId}"]`)
  if (!part) throw new Error(`no open dialog with ${testId}`)
  return part
}
const answer = async (button: 'confirm' | 'cancel') => { dialogPart(`confirm-modal-${button}`).click(); await flushPromises() }
function expectDialog(title: string, confirmLabel: string) {
  expect(dialog()?.querySelector('h2')?.textContent?.trim()).toBe(title)
  expect(dialog()?.textContent).toContain(SEARCH_WARNING)
  expect(dialogPart('confirm-modal-confirm').textContent?.trim()).toBe(confirmLabel)
  expect(dialogPart('confirm-modal-cancel').textContent?.trim()).toBe('Cancel')
}
function deferred<T>() { let resolve!: (value: T) => void; let reject!: (reason: Error) => void; const promise = new Promise<T>((yes,no) => {resolve=yes;reject=no}); return {promise,resolve,reject} }
beforeEach(() => {
  vi.resetAllMocks()
  values = {'crawler.policy':'standard','crawler.seo_index':false,'crawler.ai_robots':false,'crawler.ai_403':true,'crawler.ai_xrobots':false,'crawler.honeypot':true,'crawler.tarpit':false}
  Object.assign(values, {'crawler.observation_mode':'observe','crawler.observation_requests':240,'crawler.observation_documents':60,'crawler.observation_mib':20,'crawler.observation_concurrent':8})
  vi.mocked(getInstanceSettings).mockImplementation(async () => ({values:{...values},secrets_set:{}}))
  vi.mocked(patchInstanceSettings).mockImplementation(async patch => {Object.assign(values,patch); return {values:patch,restart_required:[]}})
  vi.mocked(getRobotsPreview).mockImplementation(async () => {
    const policy = values['crawler.policy'] as keyof typeof presets | 'custom'
    const effective = policy === 'custom' ? {seo_index:values['crawler.seo_index'] === true,ai_robots:values['crawler.ai_robots'] === true,ai_403:values['crawler.ai_403'] === true,ai_x_robots:values['crawler.ai_xrobots'] === true,honeypot:values['crawler.honeypot'] === true,tarpit:values['crawler.tarpit'] === true} : presets[policy]
    return {policy,effective,robots_txt:`# Server-generated ${policy}`}
  })
  vi.mocked(getCrawlerObservationStatus).mockResolvedValue({observation:{config:{mode:'observe',limits:{requests:240,documents:60,bytes:20971520,concurrent:8}},window_seconds:600,tracked_buckets:0,queued_events:0,dropped_events:0,untracked_buckets:0,observed_responses:0},providers:[]} as Awaited<ReturnType<typeof getCrawlerObservationStatus>>)
})
afterEach(() => wrapper?.unmount())
describe('bot protection policy and effective rules', () => {
  it('uses server Custom defaults when flags have never been stored', async () => {
    values = { 'crawler.policy': 'custom' }
    vi.mocked(getRobotsPreview).mockResolvedValue({policy:'custom', robots_txt:'User-agent: *', effective:{seo_index:true,ai_robots:true,ai_403:false,ai_x_robots:true,honeypot:false,tarpit:false}})
    mountPage(); await flushPromises()
    expect(wrapper.findAll('[role="switch"]').map(control=>control.attributes('aria-checked'))).toEqual(['true','true','false','true','false','false'])
    expect(patchInstanceSettings).not.toHaveBeenCalled()
  })
  it('rejects a preview from a different policy and reloads both snapshots on retry', async () => {
    const pending = deferred<Awaited<ReturnType<typeof getRobotsPreview>>>()
    vi.mocked(getRobotsPreview).mockReturnValueOnce(pending.promise)
    mountPage(); await flushPromises()
    values['crawler.policy']='lockdown'
    pending.resolve({policy:'lockdown',robots_txt:'Disallow: /',effective:presets.lockdown}); await flushPromises()
    expect(wrapper.find('[data-testid="effective-error"]').exists()).toBe(true)
    expect(wrapper.get('[data-testid="radio-card-custom"]').attributes('disabled')).toBeDefined()
    await select('custom')
    expect(patchInstanceSettings).not.toHaveBeenCalled()
    expect(row('seo_index').text()).not.toContain('Blocked')
    await wrapper.get('[data-testid="preview-retry"]').trigger('click'); await flushPromises()
    expect(wrapper.get<HTMLInputElement>('[data-testid="radio-card-lockdown"]').element.checked).toBe(true)
    expect(row('seo_index').text()).toContain('Blocked')
  })
  it('renders server effective preset flags instead of saved Custom switches', async () => {
    mountPage(); await flushPromises()
    expect(wrapper.findAll('[role="switch"]')).toHaveLength(0)
    expect(row('seo_index').text()).toContain('Allowed')
    expect(row('ai_403').text()).toContain('Not blocked')
    expect(row('honeypot').text()).toContain('Off')
    expect(listHoneypot).not.toHaveBeenCalled()
    expect(wrapper.findComponent(RouterLinkStub).props('to')).toEqual({path:'/admin/logs',query:{category:'honeypot'}})
  })
  it('preserves all saved Custom values across preset switches and remount', async () => {
    mountPage(); await flushPromises(); await select('custom')
    expect(wrapper.findAll('[role="switch"]')).toHaveLength(6)
    expect(row('seo_index').get('[role="switch"]').attributes('aria-checked')).toBe('false')
    await row('tarpit').get('[role="switch"]').trigger('click'); await flushPromises()
    await select('open'); await select('custom')
    expect(row('tarpit').get('[role="switch"]').attributes('aria-checked')).toBe('true')
    expect(patchInstanceSettings).toHaveBeenNthCalledWith(1, {'crawler.policy':'custom'})
    expect(patchInstanceSettings).toHaveBeenNthCalledWith(2, {'crawler.tarpit':true})
    wrapper.unmount(); mountPage(); await flushPromises()
    expect(row('tarpit').get('[role="switch"]').attributes('aria-checked')).toBe('true')
  })
  it('keeps observation settings independent across crawler presets', async () => {
    mountPage(); await flushPromises()
    await wrapper.get('[data-testid="observation-limits-toggle"] button').trigger('click')
    expect(row('observation_requests').get<HTMLInputElement>('[data-testid="stepper-value"]').element.value).toBe('240')
    await select('lockdown'); await answer('confirm')
    expect(row('observation_requests').get<HTMLInputElement>('[data-testid="stepper-value"]').element.value).toBe('240')
    expect(patchInstanceSettings).toHaveBeenCalledWith({'crawler.policy':'lockdown'})
    expect(patchInstanceSettings).not.toHaveBeenCalledWith(expect.objectContaining({'crawler.observation_requests':expect.anything()}))
  })
  it('keeps a saved observation threshold and coherent undo after a policy save', async () => {
    mountPage(); await flushPromises()
    await wrapper.get('[data-testid="observation-limits-toggle"] button').trigger('click')
    const requests = row('observation_requests')

    await requests.get<HTMLInputElement>('[data-testid="stepper-value"]').setValue('321')
    await flushPromises()
    await select('lockdown'); await answer('confirm')

    expect(requests.get<HTMLInputElement>('[data-testid="stepper-value"]').element.value).toBe('321')
    await requests.get('[data-action="undo"]').trigger('click')
    await flushPromises()
    expect(requests.get<HTMLInputElement>('[data-testid="stepper-value"]').element.value).toBe('240')
    expect(patchInstanceSettings).toHaveBeenCalledWith({'crawler.observation_requests':321})
    expect(patchInstanceSettings).toHaveBeenCalledWith({'crawler.policy':'lockdown'})
    expect(patchInstanceSettings).toHaveBeenCalledWith({'crawler.observation_requests':240})
  })
  it('retains saved policy after failure and supports Retry and Undo', async () => {
    vi.mocked(patchInstanceSettings).mockRejectedValueOnce(new Error('Policy refused'))
    mountPage(); await flushPromises(); await select('custom')
    expect(row('policy').text()).toContain('Policy refused')
    expect(wrapper.findAll('[role="switch"]')).toHaveLength(0)
    await row('policy').get('[data-action="retry"]').trigger('click'); await flushPromises()
    expect(wrapper.findAll('[role="switch"]')).toHaveLength(6)
    await row('policy').get('[data-action="undo"]').trigger('click'); await flushPromises()
    expect(values['crawler.policy']).toBe('standard')
  })
  it('blocks contradictory writes while a policy transition is pending', async () => {
    values['crawler.policy'] = 'custom'
    mountPage(); await flushPromises()
    const pending = deferred<Awaited<ReturnType<typeof patchInstanceSettings>>>()
    vi.mocked(patchInstanceSettings).mockReturnValueOnce(pending.promise)
    await select('lockdown'); await answer('confirm')
    expect(row('tarpit').get('[role="switch"]').attributes('disabled')).toBeDefined()
    await row('tarpit').get('[role="switch"]').trigger('click')
    expect(patchInstanceSettings).toHaveBeenCalledTimes(1)
    values['crawler.policy'] = 'lockdown'; pending.resolve({values:{'crawler.policy':'lockdown'},restart_required:[]}); await flushPromises()
    expect(row('seo_index').text()).toContain('Blocked')
  })
  it('blocks policy changes during a custom write and restores a failed flag', async () => {
    values['crawler.policy']='custom'; mountPage(); await flushPromises()
    const pending = deferred<Awaited<ReturnType<typeof patchInstanceSettings>>>()
    vi.mocked(patchInstanceSettings).mockReturnValueOnce(pending.promise)
    await row('tarpit').get('[role="switch"]').trigger('click')
    expect(wrapper.get('[data-testid="radio-card-open"]').attributes('disabled')).toBeDefined()
    await select('open'); expect(patchInstanceSettings).toHaveBeenCalledTimes(1)
    pending.reject(new Error('Flag refused')); await flushPromises()
    expect(row('tarpit').get('[role="switch"]').attributes('aria-checked')).toBe('false')
    expect(row('tarpit').text()).toContain('Flag refused')
  })
  it('clears obsolete effective flags and exposes a retry after preview failure', async () => {
    mountPage(); await flushPromises()
    vi.mocked(getRobotsPreview).mockRejectedValueOnce(new Error('Preview unavailable'))
    await select('lockdown'); await answer('confirm')
    expect(values['crawler.policy']).toBe('lockdown')
    expect(row('seo_index').text()).not.toContain('Allowed')
    expect(wrapper.get('[data-testid="effective-error"]').text()).toContain('Preview unavailable')
    await wrapper.get('[data-testid="preview-retry"]').trigger('click'); await flushPromises()
    expect(row('seo_index').text()).toContain('Blocked')
  })
  it('does not expose editable settings when the initial fetch fails', async () => {
    vi.mocked(getInstanceSettings).mockRejectedValueOnce(new Error('Settings unavailable'))
    mountPage(); await flushPromises()
    expect(wrapper.text()).toContain('Settings unavailable')
    expect(wrapper.findAll('[data-testid^="radio-card-"]')).toHaveLength(0)
    await wrapper.get('[data-testid="settings-retry"]').trigger('click'); await flushPromises()
    expect(wrapper.findAll('[data-testid^="radio-card-"]')).toHaveLength(5)
  })
  it('renders the exact server robots output and keeps canary available under Open', async () => {
    values['crawler.policy']='open'; mountPage(); await flushPromises()
    const robots = wrapper.findAll('button').find(b=>b.text().includes('robots.txt'))!
    await robots.trigger('click')
    expect(wrapper.get('pre').text()).toBe('# Server-generated open')
    expect(wrapper.text()).toContain('Canary')
  })
})
describe('asking before search indexing is dropped', () => {
  it('choosing Lockdown opens the dialog and sends no request', async () => {
    mountPage(); await flushPromises()
    await choose('lockdown')
    expect(patchInstanceSettings).not.toHaveBeenCalled()
    expect(getRobotsPreview).toHaveBeenCalledTimes(1)
    expectDialog('Turn on Lockdown?', 'Turn on Lockdown')
  })
  it('Cancel restores the previous preset with no request', async () => {
    mountPage(); await flushPromises()
    await choose('lockdown'); await answer('cancel')
    expect(dialog()).toBeNull()
    expect(radio('standard').element.checked).toBe(true)
    expect(radio('lockdown').element.checked).toBe(false)
    expect(row('policy').attributes('data-state')).toBe('idle')
    expect(patchInstanceSettings).not.toHaveBeenCalled()
  })
  it('Confirm sends the Lockdown request, then shows Saved with Undo', async () => {
    mountPage(); await flushPromises()
    await choose('lockdown'); await answer('confirm')
    expect(dialog()).toBeNull()
    expect(patchInstanceSettings).toHaveBeenCalledTimes(1)
    expect(patchInstanceSettings).toHaveBeenCalledWith({'crawler.policy':'lockdown'})
    expect(radio('lockdown').element.checked).toBe(true)
    expect(row('policy').attributes('data-state')).toBe('saved')
    expect(row('policy').find('[data-action="undo"]').exists()).toBe(true)
    expect(wrapper.get('.setting-warning').text()).toBe(SEARCH_WARNING)
  })
  it('turning search indexing off opens the dialog and sends no request', async () => {
    Object.assign(values, {'crawler.policy':'custom','crawler.seo_index':true})
    mountPage(); await flushPromises()
    await searchSwitch().trigger('click'); await flushPromises()
    expect(patchInstanceSettings).not.toHaveBeenCalled()
    expect(getRobotsPreview).toHaveBeenCalledTimes(1)
    expectDialog('Turn off search indexing?', 'Turn off search indexing')
  })
  it('Cancel leaves search indexing on with no request', async () => {
    Object.assign(values, {'crawler.policy':'custom','crawler.seo_index':true})
    mountPage(); await flushPromises()
    await searchSwitch().trigger('click'); await flushPromises(); await answer('cancel')
    expect(dialog()).toBeNull()
    expect(searchSwitch().attributes('aria-checked')).toBe('true')
    expect(row('seo_index').attributes('data-state')).toBe('idle')
    expect(patchInstanceSettings).not.toHaveBeenCalled()
  })
  it('Confirm sends the search indexing request, then shows Saved with Undo', async () => {
    Object.assign(values, {'crawler.policy':'custom','crawler.seo_index':true})
    mountPage(); await flushPromises()
    await searchSwitch().trigger('click'); await flushPromises(); await answer('confirm')
    expect(dialog()).toBeNull()
    expect(patchInstanceSettings).toHaveBeenCalledTimes(1)
    expect(patchInstanceSettings).toHaveBeenCalledWith({'crawler.seo_index':false})
    expect(searchSwitch().attributes('aria-checked')).toBe('false')
    expect(row('seo_index').attributes('data-state')).toBe('saved')
    expect(row('seo_index').find('[data-action="undo"]').exists()).toBe(true)
    expect(wrapper.get('.setting-warning').text()).toBe(SEARCH_WARNING)
  })
  it('turning search indexing on, and Undo back to off, send their requests with no dialog', async () => {
    values['crawler.policy'] = 'custom'
    mountPage(); await flushPromises()
    await searchSwitch().trigger('click'); await flushPromises()
    expect(dialog()).toBeNull()
    expect(patchInstanceSettings).toHaveBeenLastCalledWith({'crawler.seo_index':true})
    await row('seo_index').get('[data-action="undo"]').trigger('click'); await flushPromises()
    expect(dialog()).toBeNull()
    expect(patchInstanceSettings).toHaveBeenLastCalledWith({'crawler.seo_index':false})
  })
  it('choosing a milder preset, and Undo back to Lockdown, send their requests with no dialog', async () => {
    values['crawler.policy'] = 'lockdown'
    mountPage(); await flushPromises()
    await choose('restrictive')
    expect(dialog()).toBeNull()
    expect(patchInstanceSettings).toHaveBeenLastCalledWith({'crawler.policy':'restrictive'})
    await row('policy').get('[data-action="undo"]').trigger('click'); await flushPromises()
    expect(dialog()).toBeNull()
    expect(patchInstanceSettings).toHaveBeenLastCalledWith({'crawler.policy':'lockdown'})
  })
})
