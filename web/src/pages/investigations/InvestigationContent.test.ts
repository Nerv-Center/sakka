import { enableAutoUnmount, mount } from '@vue/test-utils'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import InvestigationContent from './InvestigationContent.vue'

enableAutoUnmount(afterEach)
afterEach(() => vi.restoreAllMocks())
const grant = { id: 'file-grant', actor_name: 'reviewer', canonical_reference: '/media/reported.svg', reason: 'Report 817: exact original file review', reference: { kind: 'media' as const, filename: 'reported.svg' }, created_at: 100, expires_at: 3700, server_now: 100, status: 'active' as const, views: 1 }
function render(contentType: string) {
  const create = vi.spyOn(URL, 'createObjectURL').mockReturnValue('blob:fixture')
  const revoke = vi.spyOn(URL, 'revokeObjectURL').mockImplementation(() => {})
  const wrapper = mount(InvestigationContent, { props: { grant, post: null, file: { blob: new Blob(['fixture'], { type: contentType }), contentType }, loading: false, ending: false, error: '', remaining: 3600, isOpen: true }, global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })] } })
  return { wrapper, create, revoke }
}
describe('original file containment', () => {
  it('offers SVG as an inert download and never mounts an executable document', () => {
    const { wrapper, create } = render('image/svg+xml')
    expect(wrapper.find('iframe, object, embed, img').exists()).toBe(false)
    expect(wrapper.get('a[download]').attributes('download')).toBe('reported.svg')
    expect((create.mock.calls[0]![0] as Blob).type).toBe('application/octet-stream')
  })
  it('previews allowed image types and revokes the object URL when content clears', async () => {
    const { wrapper, revoke } = render('image/png')
    expect(wrapper.get('img').attributes('src')).toBe('blob:fixture')
    await wrapper.setProps({ file: null, isOpen: false })
    expect(revoke).toHaveBeenCalledWith('blob:fixture')
    expect(wrapper.find('[data-private-content]').exists()).toBe(false)
  })
  it('revokes the object URL when leaving the viewer', () => {
    const { wrapper, revoke } = render('video/mp4')
    wrapper.unmount()
    expect(revoke).toHaveBeenCalledOnce()
  })
})
