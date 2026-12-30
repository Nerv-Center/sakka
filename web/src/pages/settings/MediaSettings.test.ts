import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { config, flushPromises, mount, RouterLinkStub } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import { getEncodingCatalog, getInstanceSettings, patchInstanceSettings } from '@/api/client'
import { deleteBackendConfig, getMediaConfig, getUploadUsage, migrateMedia, setDefaultUploadBackend, upsertBackendConfig } from '@/api/media'
import ConfirmModal from '@/components/ui/ConfirmModal.vue'
import ByteSizeInput from '@/components/ui/ByteSizeInput.vue'
import FormField from '@/components/ui/FormField.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import OptionSelect from '@/components/ui/OptionSelect.vue'
import NumberStepper from '@/components/ui/NumberStepper.vue'
import RangeSlider from '@/components/ui/RangeSlider.vue'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import SectionCard from '@/components/ui/SectionCard.vue'
import MediaSettings from './MediaSettings.vue'
config.global.plugins = [createI18n({ legacy: false, locale: 'en', messages: { en } })]
config.global.stubs.RouterLink = RouterLinkStub
vi.mock('@/api/client', () => ({
  getInstanceSettings: vi.fn(), patchInstanceSettings: vi.fn(), patchUserSettings: vi.fn(), patchSpaceSettings: vi.fn(), lastRestartRequired: { value: [] },
  getEncodingCatalog: vi.fn(), updateEncodingDefault: vi.fn(),
}))
vi.mock('@/api/media', () => ({
  getMediaConfig: vi.fn(), getUploadUsage: vi.fn(), upsertBackendConfig: vi.fn(), deleteBackendConfig: vi.fn(), migrateMedia: vi.fn(), setDefaultUploadBackend: vi.fn(),
}))
const VALUES = { 'media.convert.webp': true, 'media.convert.avif': false, 'media.convert.jxl': false, 'media.convert.quality': 80, 'media.convert.video_thumbnails': true, 'media.convert.video.normalize': true, 'media.convert.video.optimize': true, 'media.convert.video.crf': 23, 'media.convert.video.av1': false, 'media.convert.video.max_height': 0 }
const MEDIA = { backends: [{ name: 'local', type: 'local', path_style: false, loaded: true, upload_available: true, has_access_key: false, has_secret_key: false }], default_backend: 'local', selected_upload_backend: 'local', upload_default: 'local' as string | null, private_upload_default: 'local' as string | null, private_upload_default_with_s3: 'local' as string | null, s3_available: false, restart_required: [] as string[] }
const GB = 1073741824
const UPLOAD_KEYS = ['media.upload.site_cap_bytes', 'media.upload.free_space_floor_bytes', 'media.upload.default_allowance_bytes']
const USAGE = { used_bytes: 0, allowance_bytes: null, site_used_bytes: 19756849562, site_cap_bytes: null, free_space_floor_bytes: null }
const ENCODING = { presets: [{ id: 7, name: 'Web video', revision: 1, recipe: { version: 1, kind: 'video', quality: 80, video: { normalize: true, optimize: true, crf: 23, av1: false, max_height: 0 }, blender: null }, created_at: 1, updated_at: 1 }], templates: [], defaults: {}, limits: { image_quality_min: 1, image_quality_max: 100, video_crf_min: 0, video_crf_max: 51, video_max_height: 8192, blender_max_frame: 10000, batch_max_files: 25 }, input_extensions: { avif: ['jpg'], jxl: ['jpg'], video: ['mp4'], blender: ['blend'] } }
beforeEach(() => {
  vi.clearAllMocks()
  vi.mocked(upsertBackendConfig).mockReset()
  vi.mocked(deleteBackendConfig).mockReset()
  vi.mocked(setDefaultUploadBackend).mockReset()
  vi.spyOn(console, 'warn')
  vi.mocked(getInstanceSettings).mockResolvedValue({ values: VALUES, secrets_set: {} })
  vi.mocked(getMediaConfig).mockResolvedValue(MEDIA as never)
  vi.mocked(getUploadUsage).mockResolvedValue(USAGE)
  vi.mocked(getEncodingCatalog).mockResolvedValue(ENCODING as never)
  vi.mocked(patchInstanceSettings).mockResolvedValue({ values: VALUES, restart_required: [] })
})
afterEach(() => {
  try {
    expect(vi.mocked(console.warn).mock.calls.filter(([message]) => /Failed to resolve component: router-?link/i.test(String(message)))).toEqual([])
  } finally { vi.restoreAllMocks() }
})
describe('MediaSettings', () => {
  it('renders all conversion rows and keeps backend actions', async () => {
    const w = mount(MediaSettings); await flushPromises()
    for (const key of Object.keys(VALUES)) expect(w.find(`[data-setting-id="${key}"]`).exists(), key).toBe(true)
    expect(w.text()).toContain('local')
  })
  it('commits AVIF immediately', async () => {
    const w = mount(MediaSettings); await flushPromises()
    await w.get('[data-setting-id="media.convert.avif"] [role="switch"]').trigger('click'); await flushPromises()
    expect(patchInstanceSettings).toHaveBeenCalledWith({ 'media.convert.avif': true })
  })
  it('commits image quality on release, not while dragging', async () => {
    const w = mount(MediaSettings); await flushPromises()
    vi.mocked(patchInstanceSettings).mockClear()
    const slider = w.get('[data-setting-id="media.convert.quality"] input[type="range"]')
    ;(slider.element as HTMLInputElement).value = '70'
    await slider.trigger('input'); await flushPromises()
    expect(patchInstanceSettings).not.toHaveBeenCalled()
    await slider.trigger('change'); await flushPromises()
    expect(patchInstanceSettings).toHaveBeenCalledWith({ 'media.convert.quality': 70 })
  })
  it('preserves quality, CRF, and max-height constraints', async () => {
    const w = mount(MediaSettings); await flushPromises()
    expect(w.get('[data-setting-id="media.convert.quality"]').findComponent(RangeSlider).props()).toMatchObject({ min: 50, max: 100, step: 5 })
    expect(w.get('[data-setting-id="media.convert.video.crf"]').findComponent(RangeSlider).props()).toMatchObject({ min: 0, max: 51, step: 1 })
    expect(w.get('[data-setting-id="media.convert.video.max_height"]').findComponent(NumberStepper).props()).toMatchObject({ min: 0, max: 4320 })
  })
  it('uses the AV1 CRF ceiling after AV1 commits', async () => {
    const w = mount(MediaSettings); await flushPromises()
    await w.get('[data-setting-id="media.convert.video.av1"] [role="switch"]').trigger('click'); await flushPromises()
    expect(w.get('[data-setting-id="media.convert.video.crf"]').findComponent(RangeSlider).props('max')).toBe(63)
  })
  it('hides custom video controls while a video preset is the automatic default', async () => {
    vi.mocked(getEncodingCatalog).mockResolvedValue({ ...ENCODING, defaults: { video: 7 } } as never)
    const w = mount(MediaSettings); await flushPromises()
    expect(w.find('[data-setting-id="media.convert.video.av1"]').exists()).toBe(false)
    expect(w.find('[data-setting-id="media.convert.video_thumbnails"]').exists()).toBe(true)
  })
  it('keeps WebP quality visible when AVIF uses an automatic preset', async () => {
    vi.mocked(getEncodingCatalog).mockResolvedValue({ ...ENCODING, defaults: { avif: 7 } } as never)
    const w = mount(MediaSettings); await flushPromises()
    expect(w.find('[data-setting-id="media.convert.quality"]').exists()).toBe(true)
    expect(w.text()).toContain('WebP quality')
    expect(w.text()).toContain('AVIF uses the selected encoding preset')
  })
  it('shows the load error when the media config fails to load', async () => {
    vi.mocked(getMediaConfig).mockRejectedValue(new Error('Media config is unavailable.'))
    const w = mount(MediaSettings); await flushPromises()
    expect(w.findComponent(ErrorBanner).exists()).toBe(true)
    expect(w.findComponent(ErrorBanner).props('message')).toBe('Media config is unavailable.')
  })
  describe('upload limits', () => {
    const row = (w: ReturnType<typeof mount>, key: string) => w.get(`[data-setting-id="${key}"]`)
    const shown = (w: ReturnType<typeof mount>, key: string) => ({
      value: (row(w, key).get('input').element as HTMLInputElement).value,
      unit: row(w, key).findComponent(OptionSelect).props('modelValue'),
    })
    async function type(w: ReturnType<typeof mount>, key: string, text: string) {
      const input = row(w, key).get('input')
      ;(input.element as HTMLInputElement).value = text
      await input.trigger('input')
      await input.trigger('change')
      await flushPromises()
    }

    it('renders one row per limit in an Upload limits card', async () => {
      const w = mount(MediaSettings); await flushPromises()
      expect(w.text()).toContain('Upload limits')
      for (const key of UPLOAD_KEYS) expect(row(w, key).findComponent(ByteSizeInput).exists(), key).toBe(true)
      expect(row(w, 'media.upload.site_cap_bytes').text()).toContain('Site upload cap')
      expect(row(w, 'media.upload.free_space_floor_bytes').text()).toContain('Free disk space to keep')
      expect(row(w, 'media.upload.default_allowance_bytes').text()).toContain('Default allowance per account')
    })

    it('shows unset limits as No limit and the floor as 2 GB when absent', async () => {
      const w = mount(MediaSettings); await flushPromises()
      expect(shown(w, 'media.upload.free_space_floor_bytes')).toEqual({ value: '2', unit: 'GB' })
      expect(shown(w, 'media.upload.site_cap_bytes')).toEqual({ value: '', unit: 'GB' })
      expect(row(w, 'media.upload.site_cap_bytes').get('input').attributes('placeholder')).toBe('No limit')
    })

    it('shows stored limits', async () => {
      vi.mocked(getInstanceSettings).mockResolvedValue({ values: { ...VALUES, 'media.upload.site_cap_bytes': 50 * GB, 'media.upload.free_space_floor_bytes': 5 * GB, 'media.upload.default_allowance_bytes': 500 * 1048576 }, secrets_set: {} })
      const w = mount(MediaSettings); await flushPromises()
      expect(shown(w, 'media.upload.site_cap_bytes')).toEqual({ value: '50', unit: 'GB' })
      expect(shown(w, 'media.upload.free_space_floor_bytes')).toEqual({ value: '5', unit: 'GB' })
      expect(shown(w, 'media.upload.default_allowance_bytes')).toEqual({ value: '500', unit: 'MB' })
    })

    it('shows the site upload total under the cap', async () => {
      const w = mount(MediaSettings); await flushPromises()
      expect(row(w, 'media.upload.site_cap_bytes').text()).toContain('Uploads now: 18.4 GB')
      expect(row(w, 'media.upload.free_space_floor_bytes').text()).not.toContain('Uploads now')
    })

    it('loads the page without the site upload total when usage fails', async () => {
      vi.mocked(getUploadUsage).mockRejectedValue(new Error('usage down'))
      const w = mount(MediaSettings); await flushPromises()
      for (const key of UPLOAD_KEYS) expect(row(w, key).findComponent(ByteSizeInput).exists(), key).toBe(true)
      expect(w.text()).toContain('local')
      expect(w.text()).not.toContain('Uploads now')
      expect(w.text()).not.toContain('usage down')
    })

    it('saves an edited limit in bytes', async () => {
      const w = mount(MediaSettings); await flushPromises()
      await type(w, 'media.upload.site_cap_bytes', '50')
      expect(patchInstanceSettings).toHaveBeenCalledWith({ 'media.upload.site_cap_bytes': 50 * GB })
    })

    it('saves 0 for a cleared limit', async () => {
      const w = mount(MediaSettings); await flushPromises()
      await type(w, 'media.upload.free_space_floor_bytes', '')
      expect(patchInstanceSettings).toHaveBeenCalledWith({ 'media.upload.free_space_floor_bytes': 0 })
    })

    it.each(UPLOAD_KEYS)('offers Undo after a unit change on %s', async (key) => {
      vi.mocked(getInstanceSettings).mockResolvedValue({ values: { ...VALUES, [key]: 2 * GB }, secrets_set: {} })
      const w = mount(MediaSettings); await flushPromises()
      await row(w, key).findComponent(OptionSelect).vm.$emit('update:modelValue', 'MB')
      await flushPromises()
      expect(patchInstanceSettings).toHaveBeenLastCalledWith({ [key]: 2 * 1048576 })
      await row(w, key).get('[data-action="undo"]').trigger('click')
      await flushPromises()
      expect(patchInstanceSettings).toHaveBeenLastCalledWith({ [key]: 2 * GB })
    })

    it('does not save unreadable text and keeps it marked invalid', async () => {
      vi.mocked(getInstanceSettings).mockResolvedValue({ values: { ...VALUES, 'media.upload.site_cap_bytes': 50 * GB }, secrets_set: {} })
      const w = mount(MediaSettings); await flushPromises()
      const input = row(w, 'media.upload.site_cap_bytes').get('input')
      Object.defineProperty(input.element, 'validity', { value: { badInput: true }, configurable: true })
      await type(w, 'media.upload.site_cap_bytes', '')
      expect(patchInstanceSettings).not.toHaveBeenCalled()
      expect(input.attributes('aria-invalid')).toBe('true')
    })

    it('does not save a positive size that rounds to 0 bytes', async () => {
      const w = mount(MediaSettings); await flushPromises()
      await row(w, 'media.upload.site_cap_bytes').findComponent(OptionSelect).vm.$emit('update:modelValue', 'MB')
      await flushPromises()
      await type(w, 'media.upload.site_cap_bytes', '0.0000001')
      expect(patchInstanceSettings).not.toHaveBeenCalled()
      expect(shown(w, 'media.upload.site_cap_bytes').value).toBe('0.0000001')
      expect(row(w, 'media.upload.site_cap_bytes').get('input').attributes('aria-invalid')).toBe('true')
    })

    describe('default allowance minimum', () => {
      const KEY = 'media.upload.default_allowance_bytes'
      async function inMB(w: ReturnType<typeof mount>) {
        await row(w, KEY).findComponent(OptionSelect).vm.$emit('update:modelValue', 'MB')
        await flushPromises()
      }

      it('does not save a size below 1 MB and says so under the input', async () => {
        const w = mount(MediaSettings); await flushPromises()
        await inMB(w)
        await type(w, KEY, '0.5')
        expect(patchInstanceSettings).not.toHaveBeenCalled()
        const alert = row(w, KEY).get('[role="alert"]')
        expect(alert.text()).toBe('Enter at least 1 MB.')
        const input = row(w, KEY).get('input')
        expect(input.attributes('aria-invalid')).toBe('true')
        expect(input.attributes('aria-describedby')).toContain(alert.attributes('id'))
        expect(shown(w, KEY).value).toBe('0.5')
      })

      it('saves 1 MB and clears the message', async () => {
        const w = mount(MediaSettings); await flushPromises()
        await inMB(w)
        await type(w, KEY, '0.5')
        await type(w, KEY, '1')
        expect(patchInstanceSettings).toHaveBeenCalledWith({ [KEY]: 1048576 })
        expect(row(w, KEY).find('[role="alert"]').exists()).toBe(false)
      })

      it('clears the message when Undo puts back a saved value', async () => {
        vi.mocked(getInstanceSettings).mockResolvedValue({ values: { ...VALUES, [KEY]: 2 * 1048576 }, secrets_set: {} })
        const w = mount(MediaSettings); await flushPromises()
        await type(w, KEY, '5')
        expect(patchInstanceSettings).toHaveBeenLastCalledWith({ [KEY]: 5 * 1048576 })
        await type(w, KEY, '0.5')
        expect(row(w, KEY).find('[role="alert"]').exists()).toBe(true)
        await row(w, KEY).get('[data-action="undo"]').trigger('click')
        await flushPromises()
        expect(patchInstanceSettings).toHaveBeenLastCalledWith({ [KEY]: 2 * 1048576 })
        expect(row(w, KEY).find('[role="alert"]').exists()).toBe(false)
        expect(row(w, KEY).get('input').attributes('aria-invalid')).toBeUndefined()
      })

      it('saves an emptied allowance as no limit', async () => {
        vi.mocked(getInstanceSettings).mockResolvedValue({ values: { ...VALUES, [KEY]: 500 * 1048576 }, secrets_set: {} })
        const w = mount(MediaSettings); await flushPromises()
        await type(w, KEY, '')
        expect(patchInstanceSettings).toHaveBeenCalledWith({ [KEY]: 0 })
      })

      it('keeps the site cap and the floor free of the minimum', async () => {
        const w = mount(MediaSettings); await flushPromises()
        for (const key of ['media.upload.site_cap_bytes', 'media.upload.free_space_floor_bytes']) {
          await row(w, key).findComponent(OptionSelect).vm.$emit('update:modelValue', 'MB')
          await flushPromises()
          await type(w, key, '0.5')
          expect(patchInstanceSettings).toHaveBeenLastCalledWith({ [key]: 524288 })
          expect(row(w, key).find('[role="alert"]').exists()).toBe(false)
        }
      })
    })

    it('does not render while loading or after a load error', async () => {
      vi.mocked(getMediaConfig).mockReturnValue(new Promise(() => {}))
      const loading = mount(MediaSettings); await flushPromises()
      expect(loading.find('[data-setting-id="media.upload.site_cap_bytes"]').exists()).toBe(false)
      vi.mocked(getMediaConfig).mockRejectedValue(new Error('down'))
      const failed = mount(MediaSettings); await flushPromises()
      expect(failed.find('[data-setting-id="media.upload.site_cap_bytes"]').exists()).toBe(false)
    })
  })

  describe('backend edit form', () => {
    const S3 = { name: 'archive', type: 's3', endpoint: 'https://s3.example.com', bucket: 'media', region: 'eu-1', public_url: 'https://cdn.example.com', path_style: false, has_access_key: true, has_secret_key: true, loaded: true }
    async function mountS3() {
      vi.mocked(getMediaConfig).mockResolvedValue({ backends: [MEDIA.backends[0], S3], default_backend: 'local', s3_available: true, restart_required: [] } as never)
      const w = mount(MediaSettings); await flushPromises()
      return w
    }

    it('lays the fields out as rows', async () => {
      const w = await mountS3()
      const fields = w.findAllComponents(FormField).filter(f => f.props('layout') === 'row')
      expect(fields.length).toBe(8)
      expect(w.text()).toContain('Leave empty for us-east-1')
    })

    it('Save sends the whole form once', async () => {
      vi.mocked(upsertBackendConfig).mockResolvedValue({ backends: [MEDIA.backends[0], S3], default_backend: 'local', s3_available: true, restart_required: [] } as never)
      const w = await mountS3()
      const card = w.findAll('section, div').find(d => d.text().startsWith('archive') && d.find('button.btn-primary'))!
      const inputs = card.findAll('input[type="text"]')
      await inputs[0]!.setValue('https://s3.new.example.com')
      await card.get('button.btn-primary').trigger('click'); await flushPromises()
      expect(upsertBackendConfig).toHaveBeenCalledTimes(1)
      expect(upsertBackendConfig).toHaveBeenCalledWith(expect.objectContaining({
        name: 'archive', type: 's3', endpoint: 'https://s3.new.example.com', bucket: 'media', region: 'eu-1',
        public_url: 'https://cdn.example.com', path_style: false,
      }))
    })

    const field = (root: ReturnType<typeof mount>, label: string) =>
      root.findAllComponents(FormField).find(f => f.props('label') === label)!
    const S3_SAVED = { backends: [MEDIA.backends[0], S3], default_backend: 'local', s3_available: true, restart_required: [] }

    it('sends a cleared region as an empty string, so the server clears it', async () => {
      vi.mocked(upsertBackendConfig).mockResolvedValue(S3_SAVED as never)
      const w = await mountS3()
      const card = w.get('[data-backend="archive"]')
      await field(w, 'Region').get('input').setValue('')
      await card.get('button.btn-primary').trigger('click'); await flushPromises()
      expect(upsertBackendConfig).toHaveBeenCalledWith(expect.objectContaining({ region: '' }))
    })

    it('Save marks a blank required field and sends nothing', async () => {
      const w = await mountS3()
      await field(w, 'Bucket').get('input').setValue('')
      await w.get('[data-backend="archive"] button.btn-primary').trigger('click'); await flushPromises()
      expect(upsertBackendConfig).not.toHaveBeenCalled()
      expect(field(w, 'Bucket').props('invalid')).toBe(true)
      expect(field(w, 'Bucket').text()).toContain('Required')
      expect(field(w, 'Endpoint').props('invalid')).toBeFalsy()
    })

    async function openNewS3Form(w: ReturnType<typeof mount>) {
      await w.findAll('button').find(b => b.text().includes('Add backend'))!.trigger('click')
      const form = w.findAllComponents(SectionCard).find(c => c.props('title') === 'New backend')!
      await field(form, 'Name').get('input').setValue('wasabi')
      return form
    }
    const NEW_S3 = { Endpoint: 'https://s3.wasabisys.com', Bucket: 'site-media', Region: 'eu-central-1', 'Public URL': 'https://media.example.com', 'Access key': 'AKIANEW', 'Secret key': 'new-secret' }

    it('Add with type S3 sends every field in one request', async () => {
      vi.mocked(upsertBackendConfig).mockResolvedValue(S3_SAVED as never)
      const w = await mountS3()
      const form = await openNewS3Form(w)
      for (const [label, value] of Object.entries(NEW_S3)) await field(form, label).get('input').setValue(value)
      await form.get('button.btn-primary').trigger('click'); await flushPromises()
      expect(upsertBackendConfig).toHaveBeenCalledTimes(1)
      expect(upsertBackendConfig).toHaveBeenCalledWith({
        name: 'wasabi', type: 's3', endpoint: 'https://s3.wasabisys.com', bucket: 'site-media', region: 'eu-central-1',
        public_url: 'https://media.example.com', access_key: 'AKIANEW', secret_key: 'new-secret', path_style: false,
      })
    })

    it('Add with a required S3 field blank shows the error and adds nothing', async () => {
      const w = await mountS3()
      const form = await openNewS3Form(w)
      for (const [label, value] of Object.entries(NEW_S3)) if (label !== 'Bucket') await field(form, label).get('input').setValue(value)
      await form.get('button.btn-primary').trigger('click'); await flushPromises()
      expect(upsertBackendConfig).not.toHaveBeenCalled()
      expect(field(form, 'Bucket').props('invalid')).toBe(true)
      expect(field(form, 'Bucket').text()).toContain('Required')
      expect(w.find('[data-backend="wasabi"]').exists()).toBe(false)
    })

    it('Add with type local sends only the name and the type', async () => {
      vi.mocked(upsertBackendConfig).mockResolvedValue(S3_SAVED as never)
      const w = await mountS3()
      const form = await openNewS3Form(w)
      await field(form, 'Type').findComponent(SearchSelect).vm.$emit('update:modelValue', 'local'); await flushPromises()
      expect(field(form, 'Bucket')).toBeUndefined()
      await form.get('button.btn-primary').trigger('click'); await flushPromises()
      expect(upsertBackendConfig).toHaveBeenCalledWith({ name: 'wasabi', type: 'local' })
    })

    it('leaves blank keys out of the request, so the stored keys stay', async () => {
      vi.mocked(upsertBackendConfig).mockResolvedValue({ backends: [MEDIA.backends[0], S3], default_backend: 'local', s3_available: true, restart_required: [] } as never)
      const w = await mountS3()
      const card = w.get('[data-backend="archive"]')
      const sent = () => JSON.parse(JSON.stringify(vi.mocked(upsertBackendConfig).mock.lastCall![0]))
      await card.get('button.btn-primary').trigger('click'); await flushPromises()
      expect(sent()).not.toHaveProperty('access_key')
      expect(sent()).not.toHaveProperty('secret_key')
      const [accessKey, secretKey] = card.findAll('input[type="password"]')
      await accessKey!.setValue('AKIANEW'); await secretKey!.setValue('new-secret')
      await card.get('button.btn-primary').trigger('click'); await flushPromises()
      expect(sent()).toMatchObject({ access_key: 'AKIANEW', secret_key: 'new-secret' })
    })

    it.each([false, true])('names each Type picker by its label (S3 available: %s)', async s3Available => {
      vi.mocked(getMediaConfig).mockResolvedValue({ ...MEDIA, s3_available: s3Available } as never)
      const w = mount(MediaSettings); await flushPromises()
      await w.findAll('button').find(b => b.text().includes('Add backend'))!.trigger('click')
      const pickers = w.findAllComponents(FormField).filter(f => f.props('label') === 'Type')
      expect(pickers).toHaveLength(2)
      for (const picker of pickers) {
        const [labelId] = picker.get('button[aria-haspopup="listbox"]').attributes('aria-labelledby')?.split(' ') ?? []
        expect(labelId).toBeTruthy()
        expect(picker.get(`[id="${labelId}"]`).text()).toBe('Type')
      }
    })

    it('lays the new backend form out as rows', async () => {
      const w = await mountS3()
      await w.findAll('button').find(b => b.text().includes('Add backend'))!.trigger('click')
      const all = w.findAllComponents(FormField)
      const name = all.findIndex(f => f.props('label') === 'Name')
      expect(name).toBeGreaterThanOrEqual(0)
      expect(all[name]!.props('layout')).toBe('row')
      expect(all[name + 1]!.props('label')).toBe('Type')
      expect(all[name + 1]!.props('layout')).toBe('row')
    })
  })

  describe('default storage for uploads', () => {
    const local = MEDIA.backends[0]!
    const archive = {
      ...local, name: 'archive', type: 's3', endpoint: 'https://storage.example.com', bucket: 'media',
      public_url: 'https://cdn.example.com', has_access_key: true, has_secret_key: true,
    }
    const studio = { ...local, name: 'studio' }
    const storage = { ...MEDIA, backends: [local, archive, studio], s3_available: true }
    const card = (w: ReturnType<typeof mount>, name: string) => w.get(`[data-backend="${name}"]`)
    const action = (w: ReturnType<typeof mount>, name: string, label: string) =>
      card(w, name).findAll('button').find(button => button.text() === label)
    const bucket = (w: ReturnType<typeof mount>) => w.findAllComponents(FormField).find(f => f.props('label') === 'Bucket')!.get('input')

    it('saves the default while keeping a sibling draft and disabling competing changes', async () => {
      vi.mocked(getMediaConfig).mockResolvedValue(storage)
      let finish!: (value: typeof storage) => void
      vi.mocked(setDefaultUploadBackend).mockReturnValueOnce(new Promise(resolve => { finish = resolve }))
      const w = mount(MediaSettings); await flushPromises()
      expect(card(w, 'local').text()).toContain('Default for uploads')
      expect(action(w, 'local', 'Remove')).toBeUndefined()
      expect(action(w, 'archive', 'Make default')).toBeDefined()
      await bucket(w).setValue('draft-bucket')
      expect(action(w, 'archive', 'Make default')).toBeUndefined()
      await action(w, 'studio', 'Make default')!.trigger('click')
      expect(setDefaultUploadBackend).toHaveBeenCalledWith('studio')
      expect(action(w, 'studio', 'Make default')!.attributes('disabled')).toBeDefined()
      expect(action(w, 'archive', 'Save')!.attributes('disabled')).toBeDefined()
      expect(action(w, 'archive', 'Remove')!.attributes('disabled')).toBeDefined()
      finish({ ...storage, upload_default: 'studio', selected_upload_backend: 'studio' })
      await flushPromises()
      expect(card(w, 'studio').text()).toContain('Default for uploads')
      expect(action(w, 'studio', 'Remove')).toBeUndefined()
      expect(action(w, 'local', 'Remove')).toBeDefined()
      expect((bucket(w).element as HTMLInputElement).value).toBe('draft-bucket')
    })

    it('warns before saving a change to the sole default and marks it for restart after saving', async () => {
      const only = { ...storage, backends: [archive], selected_upload_backend: 'archive', upload_default: 'archive' }
      vi.mocked(getMediaConfig).mockResolvedValue(only)
      vi.mocked(upsertBackendConfig).mockResolvedValueOnce({
        ...only, upload_default: null, restart_required: ['archive'],
        backends: [{ ...archive, bucket: 'replacement', upload_available: false }],
      })
      const w = mount(MediaSettings); await flushPromises()
      await bucket(w).setValue('replacement')
      expect(card(w, 'archive').text()).toContain('Saving will pause uploads to archive until Sakka restarts.')
      await action(w, 'archive', 'Save')!.trigger('click'); await flushPromises()
      expect(upsertBackendConfig).toHaveBeenCalledWith(expect.objectContaining({ name: 'archive', bucket: 'replacement' }))
      expect(card(w, 'archive').get('[data-badge="restart"]').text()).toBe('restart')
      expect(card(w, 'archive').text()).toContain('Default for uploads')
      expect(action(w, 'archive', 'Remove')).toBeUndefined()
    })

    it('requires an explicit available replacement and keeps the selected backend after a refusal', async () => {
      const missing = { ...storage, backends: [archive, { ...studio, upload_available: false }], upload_default: null, restart_required: ['studio'] }
      vi.mocked(getMediaConfig).mockResolvedValue(missing)
      vi.mocked(setDefaultUploadBackend).mockRejectedValueOnce(new Error('archive changed. Restore it and restart Sakka.'))
        .mockResolvedValueOnce({ ...missing, upload_default: 'archive', selected_upload_backend: 'archive' })
      const w = mount(MediaSettings); await flushPromises()
      expect(setDefaultUploadBackend).not.toHaveBeenCalled()
      expect(w.text()).toContain('Default storage is unavailable.')
      expect(action(w, 'studio', 'Make default')).toBeUndefined()
      await action(w, 'archive', 'Make default')!.trigger('click')
      w.getComponent(ConfirmModal).vm.$emit('confirm'); await flushPromises()
      expect(w.findComponent(ConfirmModal).exists()).toBe(false)
      expect(w.getComponent(ErrorBanner).text()).toContain('archive changed. Restore it and restart Sakka.')
      expect(card(w, 'archive').text()).not.toContain('Default for uploads')
      await action(w, 'archive', 'Make default')!.trigger('click')
      w.getComponent(ConfirmModal).vm.$emit('confirm'); await flushPromises()
      expect(card(w, 'archive').text()).toContain('Default for uploads')
      expect(w.text()).not.toContain('Default storage is unavailable.')
    })

    it.each([
      { privateDefault: 'studio', lines: ['New uploads can be opened by anyone on the internet with the link.', 'Private spaces are not affected.'] },
      { privateDefault: null, lines: ['New uploads can be opened by anyone on the internet with the link.', "Private spaces can't upload without local storage."] },
    ])('asks before making an S3 storage the default (private uploads: $privateDefault)', async ({ privateDefault, lines }) => {
      // The current default does not say where private files go after the switch.
      const current = privateDefault ? null : 'local'
      vi.mocked(getMediaConfig).mockResolvedValue({ ...storage, private_upload_default: current, private_upload_default_with_s3: privateDefault })
      vi.mocked(setDefaultUploadBackend).mockResolvedValue({ ...storage, upload_default: 'archive', selected_upload_backend: 'archive' })
      const w = mount(MediaSettings); await flushPromises()
      await action(w, 'archive', 'Make default')!.trigger('click')
      const dialog = w.getComponent(ConfirmModal)
      expect(dialog.props()).toMatchObject({
        title: 'Change default storage', subject: { name: 'archive', label: 'S3 storage' }, details: lines,
        confirmLabel: 'Make default', variant: 'primary',
      })
      dialog.vm.$emit('cancel'); await flushPromises()
      expect(w.findComponent(ConfirmModal).exists()).toBe(false)
      expect(setDefaultUploadBackend).not.toHaveBeenCalled()

      await action(w, 'archive', 'Make default')!.trigger('click')
      w.getComponent(ConfirmModal).vm.$emit('confirm'); await flushPromises()
      expect(setDefaultUploadBackend).toHaveBeenCalledExactlyOnceWith('archive')
    })

    it('makes a local storage the default without asking', async () => {
      vi.mocked(getMediaConfig).mockResolvedValue(storage)
      vi.mocked(setDefaultUploadBackend).mockResolvedValue({ ...storage, upload_default: 'studio', selected_upload_backend: 'studio' })
      const w = mount(MediaSettings); await flushPromises()
      await action(w, 'studio', 'Make default')!.trigger('click'); await flushPromises()
      expect(w.findComponent(ConfirmModal).exists()).toBe(false)
      expect(setDefaultUploadBackend).toHaveBeenCalledExactlyOnceWith('studio')
    })

    it.each([
      { name: 'archive', label: 'S3 storage' },
      { name: 'studio', label: 'Local storage' },
    ])('names $name and its type in the removal dialog, without a sentence', async ({ name, label }) => {
      vi.mocked(getMediaConfig).mockResolvedValue(storage)
      const w = mount(MediaSettings); await flushPromises()
      await action(w, name, 'Remove')!.trigger('click')
      const { title, subject, message, details } = w.getComponent(ConfirmModal).props()
      expect({ title, subject, message, details }).toEqual({
        title: 'Remove backend', subject: { name, label }, message: undefined, details: undefined,
      })
    })

    it('keeps the backend and explains a refused removal', async () => {
      vi.mocked(getMediaConfig).mockResolvedValue(storage)
      vi.mocked(deleteBackendConfig).mockRejectedValueOnce(new Error('Cannot remove archive. Move its files to another backend first.'))
      const w = mount(MediaSettings); await flushPromises()
      await bucket(w).setValue('draft-bucket')
      await action(w, 'archive', 'Remove')!.trigger('click')
      w.getComponent(ConfirmModal).vm.$emit('confirm'); await flushPromises()
      expect(deleteBackendConfig).toHaveBeenCalledWith({ name: 'archive' })
      expect(w.getComponent(ErrorBanner).text()).toContain('Cannot remove archive. Move its files to another backend first.')
      expect(w.findComponent(ConfirmModal).exists()).toBe(false)
      expect((bucket(w).element as HTMLInputElement).value).toBe('draft-bucket')
    })
  })

  it('does not let Add overwrite an existing backend', async () => {
    const w = mount(MediaSettings); await flushPromises()
    await w.findAll('button').find(b => b.text() === 'Add backend')!.trigger('click')
    await w.get('input[placeholder="wasabi"]').setValue(' local ')
    const add = w.findAll('button').find(b => b.text() === 'Add')!
    expect(add.attributes('disabled')).toBeDefined()
    await add.trigger('click')
    expect(upsertBackendConfig).not.toHaveBeenCalled()
  })

  describe('backends waiting for a restart', () => {
    const ARCHIVE = { name: 'archive', type: 'local', path_style: false, has_access_key: false, has_secret_key: false, loaded: true }
    const config = (restart_required: string[], backends = [MEDIA.backends[0], ARCHIVE]) =>
      ({ backends, default_backend: 'local', s3_available: false, restart_required }) as never
    const badge = (w: ReturnType<typeof mount>, name: string) => w.find(`[data-backend="${name}"] [data-badge="restart"]`)

    it('shows no badge and no restart line when nothing waits', async () => {
      vi.mocked(getMediaConfig).mockResolvedValue(config([]))
      const w = mount(MediaSettings); await flushPromises()
      expect(w.find('[data-badge="restart"]').exists()).toBe(false)
      expect(w.text()).not.toContain('require a server restart')
    })

    it('marks the backends the loaded config lists, after the name', async () => {
      vi.mocked(getMediaConfig).mockResolvedValue(config(['archive']))
      const w = mount(MediaSettings); await flushPromises()
      expect(badge(w, 'archive').text()).toBe('restart')
      expect(badge(w, 'archive').element.closest('h2')?.textContent?.trim()).toMatch(/^archive\s*restart$/)
      expect(badge(w, 'local').exists()).toBe(false)
    })

    it('marks a backend once its save lists it, and clears it when a save no longer does', async () => {
      vi.mocked(getMediaConfig).mockResolvedValue(config([]))
      const w = mount(MediaSettings); await flushPromises()
      const save = () => w.get('[data-backend="archive"] button.btn-primary').trigger('click')
      vi.mocked(upsertBackendConfig).mockResolvedValueOnce(config(['archive']))
      await save(); await flushPromises()
      expect(badge(w, 'archive').exists()).toBe(true)
      vi.mocked(upsertBackendConfig).mockResolvedValueOnce(config([]))
      await save(); await flushPromises()
      expect(badge(w, 'archive').exists()).toBe(false)
    })

    it('keeps a removed backend the server still uses as a card with only its name and badges', async () => {
      vi.mocked(getMediaConfig).mockResolvedValue(config(['archive', 'old-minio']))
      const w = mount(MediaSettings); await flushPromises()
      const removed = w.get('[data-backend-removed="old-minio"]')
      expect(removed.get('h2').text()).toMatch(/^old-minio\s*removed\s*restart$/)
      expect(removed.find('[data-badge="restart"]').exists()).toBe(true)
      expect(removed.findAll('input, button')).toHaveLength(0)
      expect(w.find('[data-backend="old-minio"]').exists()).toBe(false)
      expect(w.find('[data-backend-removed="archive"]').exists()).toBe(false)
      const cards = w.findAll('[data-backend], [data-backend-removed]').map(c => c.attributes('data-backend') ?? c.attributes('data-backend-removed'))
      expect(cards).toEqual(['local', 'archive', 'old-minio'])
    })

    it('marks a backend the server has not loaded as unavailable in the migration pickers', async () => {
      const added = { ...ARCHIVE, loaded: false }
      vi.mocked(getMediaConfig).mockResolvedValue(config(['archive', 'local'], [MEDIA.backends[0], added]))
      const w = mount(MediaSettings); await flushPromises()
      for (const label of ['From', 'To']) {
        const field = w.findAllComponents(FormField).find(f => f.props('label') === label)!
        await field.get('.select-trigger').trigger('click')
        const option = (name: string) => field.findAll('[role="option"]').find(o => o.text().startsWith(name))!
        expect(option('archive').attributes('aria-disabled')).toBe('true')
        expect(option('archive').get('[data-badge="restart"]').text()).toBe('restart')
        expect(option('local').attributes('aria-disabled')).toBeUndefined()
        expect(option('local').find('[data-badge]').exists()).toBe(false)
        await option('archive').trigger('click')
        expect(field.findComponent(SearchSelect).emitted('update:modelValue')).toBeUndefined()
      }
    })

    it('shows a backend this page removes as a removed card', async () => {
      vi.mocked(getMediaConfig).mockResolvedValue(config([]))
      vi.mocked(deleteBackendConfig).mockResolvedValue(config(['archive'], [MEDIA.backends[0]]))
      const w = mount(MediaSettings); await flushPromises()
      await w.get('[data-backend="archive"] button.btn-danger').trigger('click')
      w.findComponent(ConfirmModal).vm.$emit('confirm'); await flushPromises()
      expect(deleteBackendConfig).toHaveBeenCalledWith({ name: 'archive' })
      expect(w.find('[data-backend="archive"]').exists()).toBe(false)
      expect(w.find('[data-backend-removed="archive"] [data-badge="restart"]').exists()).toBe(true)
    })
  })

  describe('migration', () => {
    it('labels S3 storages, warns when files go to one and sends the bare names', async () => {
      const cold = { ...MEDIA.backends[0]!, name: 'cold', type: 's3' }
      vi.mocked(getMediaConfig).mockResolvedValue({ ...MEDIA, backends: [cold, MEDIA.backends[0]!] })
      vi.mocked(migrateMedia).mockResolvedValue({ migrated: 0, failed: [] } as never)
      const w = mount(MediaSettings); await flushPromises()
      const picker = (label: string) => w.findAllComponents(FormField).find(f => f.props('label') === label)!
      const pick = async (label: string, option: string) => {
        await picker(label).get('.select-trigger').trigger('click')
        const options = picker(label).findAll('[role="option"]')
        expect(options.map(o => o.text())).toEqual(['cold (S3)', 'local'])
        await options.find(o => o.text() === option)!.trigger('click')
      }
      const warning = 'Private files can be opened by anyone on the internet with the link.'
      await pick('From', 'cold (S3)')
      await pick('To', 'local')
      expect(w.text()).not.toContain(warning)
      await pick('From', 'local')
      await pick('To', 'cold (S3)')
      expect(w.text()).toContain(warning)
      await w.findAll('button').find(b => b.text() === 'Preview')!.trigger('click'); await flushPromises()
      expect(migrateMedia).toHaveBeenCalledWith('local', 'cold', { dryRun: true })
    })

    it('reports a migration and a later error without counting distinct files', async () => {
      const archive = { ...MEDIA.backends[0]!, name: 'archive' }
      vi.mocked(getMediaConfig).mockResolvedValue({ ...MEDIA, backends: [...MEDIA.backends, archive] } as never)
      vi.mocked(migrateMedia).mockResolvedValue({
        migrated: 1, skipped: 0, failed: [{ filename: 'a.mov', error: 'Refused', status: 500 }],
      })
      const w = mount(MediaSettings); await flushPromises()
      const pickers = w.findAllComponents(FormField).filter(f => ['From', 'To'].includes(f.props('label') as string))
      for (const [index, name] of ['archive', 'local'].entries()) {
        pickers[index]!.findComponent(SearchSelect).vm.$emit('update:modelValue', name)
      }
      await flushPromises()
      await w.findAll('button').find(b => b.text() === 'Migrate')!.trigger('click')
      await flushPromises()
      expect(w.findAll('p').map(p => p.text())).toContain('1 file migrated, 1 error')
      expect(w.findAll('li').filter(li => li.text().includes('a.mov')).map(li => li.text()))
        .toEqual(['a.mov — Refused'])
    })

    it('lists the files that were not moved below the buttons', async () => {
      const archive = { ...MEDIA.backends[0]!, name: 'archive' }
      vi.mocked(getMediaConfig).mockResolvedValue({ ...MEDIA, backends: [...MEDIA.backends, archive] })
      vi.mocked(migrateMedia).mockResolvedValue({ migrated: 0, skipped: 0, failed: [
        { filename: 'a.mov', error: 'The file could not be read. The reason is in the server log.', status: 500 },
        { filename: 'b.mov', error: 'Not tried. The storage stopped answering.', status: 500 },
      ] })
      const w = mount(MediaSettings); await flushPromises()
      const pickers = w.findAllComponents(FormField).filter(f => ['From', 'To'].includes(f.props('label') as string))
      for (const [index, name] of ['archive', 'local'].entries()) {
        pickers[index]!.findComponent(SearchSelect).vm.$emit('update:modelValue', name)
      }
      await flushPromises()
      const start = w.findAll('button').find(b => b.text() === 'Migrate')!
      await start.trigger('click'); await flushPromises()
      expect(w.findAll('p').map(p => p.text())).toContain('0 files migrated, 2 errors')
      const lines = w.findAll('li').filter(line => line.text().includes('.mov'))
      expect(lines.map(line => line.text())).toEqual([
        'a.mov — The file could not be read. The reason is in the server log.',
        'b.mov — Not tried. The storage stopped answering.',
      ])
      expect(start.element.compareDocumentPosition(lines[0]!.element) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()
    })

    it('names the From and To pickers by their labels', async () => {
      const archive = { name: 'archive', type: 'local', path_style: false, loaded: true }
      vi.mocked(getMediaConfig).mockResolvedValue({ ...MEDIA, backends: [...MEDIA.backends, archive] } as never)
      const w = mount(MediaSettings); await flushPromises()
      for (const label of ['From', 'To']) {
        const field = w.findAllComponents(FormField).find(f => f.props('label') === label)!
        const [labelId] = field.get('button[aria-haspopup="listbox"]').attributes('aria-labelledby')?.split(' ') ?? []
        expect(labelId, label).toBeTruthy()
        expect(field.get(`[id="${labelId}"]`).text()).toBe(label)
      }
    })
  })
})
