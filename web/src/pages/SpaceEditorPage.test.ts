import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { createMemoryHistory, createRouter } from 'vue-router'
import {
  getSpace, updateSpace, getSettings, listSpaces, listCategories,
  listSpacePermissions, listUsers, getThemeAssignments, listGitRemotes,
} from '@/api/client'
import { listMediaBackends } from '@/api/media'
import en from '@/i18n/locales/en.json'
import MediaPickerModal from '@/components/MediaPickerModal.vue'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import LicensePicker from '@/components/ui/LicensePicker.vue'
import SpaceEditorPage from './SpaceEditorPage.vue'

vi.mock('@/api/client', () => ({
  getSpace: vi.fn(), updateSpace: vi.fn(), getSettings: vi.fn(),
  listSpaces: vi.fn(), listCategories: vi.fn(), listPosts: vi.fn(),
  createCategory: vi.fn(), updateCategory: vi.fn(), deleteCategory: vi.fn(),
  listSpacePermissions: vi.fn(), setSpacePermission: vi.fn(), deleteSpacePermission: vi.fn(),
  listUsers: vi.fn(), getThemeAssignments: vi.fn(), listGitRemotes: vi.fn(),
}))
vi.mock('@/api/media', () => ({ listMediaBackends: vi.fn() }))
const operator = vi.hoisted(() => ({ value: false, answer: true }))
vi.mock('@/composables/useOperator', () => ({
  useOperator: () => ({
    isOperator: operator,
    refreshOperator: async () => {
      await Promise.resolve()
      operator.value = operator.answer
    },
  }),
}))
enableAutoUnmount(afterEach)

const space = { name: 'Notes', slug: 'notes', description: '', space_type: 'blog', visibility: 'public' }

beforeEach(() => {
  vi.resetAllMocks()
  operator.value = false
  operator.answer = true
  vi.mocked(getSpace).mockResolvedValue(space as never)
  vi.mocked(getSettings).mockResolvedValue({ themes: ['vanilla-base'], config: { default_license: 'CC BY 4.0' } } as never)
  vi.mocked(listSpaces).mockResolvedValue([])
  vi.mocked(listCategories).mockResolvedValue([])
  vi.mocked(listSpacePermissions).mockResolvedValue([])
  vi.mocked(listUsers).mockResolvedValue([])
  vi.mocked(getThemeAssignments).mockResolvedValue([])
  vi.mocked(listGitRemotes).mockResolvedValue([])
  vi.mocked(listMediaBackends).mockResolvedValue({ default_backend: 'local', upload_backend: 'local', private_upload_backend: 'local', backends: ['bunny', 'local'], s3_backends: ['bunny'] })
})

// The locale files are compiled when they are imported, so a message in `en`
// is an object. Texts to compare with come from `t`.
const i18n = createI18n({ legacy: false, locale: 'en', messages: { en } })
const { t } = i18n.global

function storageSelect(wrapper: ReturnType<typeof mount>) {
  return wrapper.findAllComponents(SearchSelect).find(s => (s.props('options') as { slug: string }[]).some(o => o.slug === 'bunny'))
}

async function saveChanges(wrapper: ReturnType<typeof mount>) {
  await wrapper.findAll('button').find(button => button.text() === t('pages.spaceEditorPage.save'))!.trigger('click')
  await flushPromises()
}

async function render() {
  const router = createRouter({ history: createMemoryHistory(), routes: [{ path: '/admin/spaces/:slug', component: SpaceEditorPage }, { path: '/:rest(.*)*', component: { template: '<div />' } }] })
  await router.push('/admin/spaces/notes')
  const wrapper = mount(SpaceEditorPage, { attachTo: document.body, global: { plugins: [router, i18n], stubs: { MediaPickerModal: true } } })
  await flushPromises()
  return wrapper
}

describe('space editor instance defaults', () => {
  it('names the instance default backend in the empty option and the placeholder', async () => {
    const wrapper = await render()
    const select = storageSelect(wrapper)!
    expect(select.props('placeholder')).toBe('Instance default (local)')
    expect((select.props('options') as { name: string, slug: string }[])[0]).toEqual({ name: 'Instance default (local)', slug: '' })
  })

  it('marks S3 storages by name and saves the bare name', async () => {
    vi.mocked(updateSpace).mockResolvedValue({ ...space, backend_name: 'bunny' } as never)
    const wrapper = await render()
    const select = storageSelect(wrapper)!
    expect(select.props('options')).toEqual([
      { name: 'Instance default (local)', slug: '' },
      { name: 'bunny (S3)', slug: 'bunny' },
      { name: 'local', slug: 'local' },
    ])
    select.vm.$emit('update:modelValue', 'bunny')
    await flushPromises()
    await saveChanges(wrapper)
    expect(updateSpace).toHaveBeenCalledExactlyOnceWith('notes', expect.objectContaining({ backend_name: 'bunny' }))
  })

  it('marks an S3 instance default', async () => {
    vi.mocked(listMediaBackends).mockResolvedValue({ default_backend: 'bunny', upload_backend: 'bunny', private_upload_backend: 'local', backends: ['bunny', 'local'], s3_backends: ['bunny'] })
    const select = storageSelect(await render())!
    expect(select.props('placeholder')).toBe('Instance default (bunny (S3))')
  })

  it.each([
    ['both storages', 'bunny', 'local', 'Instance default (bunny (S3))', 'Instance default (local)'],
    ['no private storage', 'bunny', null, 'Instance default (bunny (S3))', 'Instance default'],
    ['no public storage', null, 'local', 'Instance default', 'Instance default (local)'],
  ])('names the storage an upload goes to for the chosen visibility: %s', async (_, upload, privateUpload, open, closed) => {
    vi.mocked(listMediaBackends).mockResolvedValue({ default_backend: 'local', upload_backend: upload, private_upload_backend: privateUpload, backends: ['bunny', 'local'], s3_backends: ['bunny'] })
    const wrapper = await render()
    const select = storageSelect(wrapper)!
    const visibility = wrapper.findAll('select').find(element => element.element.value === 'public')!
    for (const [value, label] of [['public', open], ['private', closed], ['unlisted', open]] as const) {
      await visibility.setValue(value)
      expect(select.props('placeholder'), value).toBe(label)
      expect((select.props('options') as { name: string }[])[0]!.name, value).toBe(label)
    }
  })

  it('hides the media section when there is a single backend', async () => {
    vi.mocked(listMediaBackends).mockResolvedValue({ default_backend: 'local', upload_backend: 'local', private_upload_backend: 'local', backends: ['local'], s3_backends: [] })
    const wrapper = await render()
    expect(wrapper.text()).not.toContain(t('pages.spaceEditorPage.labelStorageBackend'))
  })

  it('names the instance default license in the license placeholder', async () => {
    const wrapper = await render()
    expect(wrapper.getComponent(LicensePicker).props('placeholder')).toBe('Instance default (CC BY 4.0)')
  })
})

it('waits for the operator rights before it leaves out the git remotes', async () => {
  vi.mocked(listGitRemotes).mockResolvedValue([{ codename: 'mirror' }] as never)
  const wrapper = await render()
  expect(wrapper.text()).toContain(t('pages.spaceEditorPage.sectionGitRemote'))
})

// The server answers the list of git remotes only for operators.
it('opens for an administrator who is not an operator', async () => {
  operator.answer = false
  vi.mocked(getSpace).mockResolvedValue({ ...space, visibility: 'private' } as never)
  vi.mocked(listGitRemotes).mockRejectedValue(new Error('Operator permission required'))
  const wrapper = await render()
  expect(wrapper.text()).not.toContain('Operator permission required')
  expect(wrapper.text()).not.toContain(t('pages.spaceEditorPage.sectionGitRemote'))
  const values = wrapper.findAll<HTMLSelectElement>('select').map(select => select.element.value)
  expect(values).toContain('private')
})

it('clears the optional settings that were emptied', async () => {
  const filled = {
    ...space, description: 'About', default_visibility: 'unlisted', default_license: 'MIT',
    backend_name: 'bunny', git_remote: 'mirror',
  }
  vi.mocked(getSpace).mockResolvedValue(filled as never)
  vi.mocked(listGitRemotes).mockResolvedValue([{ codename: 'mirror' }] as never)
  vi.mocked(updateSpace).mockResolvedValue(space as never)
  const wrapper = await render()
  const fields = wrapper.findAll<HTMLInputElement>('input, select, textarea')
  const field = (value: string) => fields.find(element => element.element.value === value)!
  await field('About').setValue('')
  await field('unlisted').setValue('')
  await field('mirror').setValue('')
  wrapper.getComponent(LicensePicker).vm.$emit('update:modelValue', '')
  storageSelect(wrapper)!.vm.$emit('update:modelValue', '')
  await flushPromises()
  await saveChanges(wrapper)
  expect(updateSpace).toHaveBeenCalledExactlyOnceWith('notes', expect.objectContaining({
    description: '', default_visibility: '', default_license: '', backend_name: '', git_remote: '',
  }))
})

describe('settings in a save', () => {
  const optional = ['description', 'default_visibility', 'default_license', 'backend_name', 'git_remote']
  const sent = () => vi.mocked(updateSpace).mock.calls.map(([, data]) => optional.filter(key => key in data))
  const field = (wrapper: ReturnType<typeof mount>, value: string) =>
    wrapper.findAll<HTMLInputElement>('input, select, textarea').find(element => element.element.value === value)!

  it('leaves out the visibility, name and type when only the description changed', async () => {
    vi.mocked(getSpace).mockResolvedValue({ ...space, description: 'About' } as never)
    vi.mocked(updateSpace).mockResolvedValue(space as never)
    const wrapper = await render()
    await field(wrapper, 'About').setValue('News')
    await saveChanges(wrapper)
    expect(vi.mocked(updateSpace).mock.calls).toEqual([['notes', { description: 'News' }]])
  })

  it('sends only the visibility when only that changed', async () => {
    vi.mocked(updateSpace).mockResolvedValue({ ...space, visibility: 'private' } as never)
    const wrapper = await render()
    await field(wrapper, 'public').setValue('private')
    await saveChanges(wrapper)
    expect(vi.mocked(updateSpace).mock.calls).toEqual([['notes', { visibility: 'private' }]])
  })

  it('leaves out empty settings when only the name changed', async () => {
    vi.mocked(updateSpace).mockResolvedValue(space as never)
    const wrapper = await render()
    await field(wrapper, 'Notes').setValue('Diary')
    await saveChanges(wrapper)
    expect(updateSpace).toHaveBeenCalledExactlyOnceWith('notes', expect.objectContaining({ name: 'Diary' }))
    expect(sent()).toEqual([[]])
  })

  it('sends only the emptied setting, and only once', async () => {
    vi.mocked(getSpace).mockResolvedValue({ ...space, description: 'About', default_license: 'MIT', backend_name: 'bunny' } as never)
    vi.mocked(updateSpace).mockResolvedValue({ ...space, default_license: 'MIT', backend_name: 'bunny' } as never)
    const wrapper = await render()
    await field(wrapper, 'About').setValue('')
    await saveChanges(wrapper)
    expect(updateSpace).toHaveBeenCalledExactlyOnceWith('notes', expect.objectContaining({ description: '' }))
    await field(wrapper, 'Notes').setValue('Diary')
    await saveChanges(wrapper)
    expect(sent()).toEqual([['description'], []])
  })

  it('sends a changed setting again after a failed save', async () => {
    vi.mocked(getSpace).mockResolvedValue({ ...space, description: 'About' } as never)
    vi.mocked(updateSpace).mockRejectedValueOnce(new Error('offline')).mockResolvedValue(space as never)
    const wrapper = await render()
    await field(wrapper, 'About').setValue('')
    await saveChanges(wrapper)
    await saveChanges(wrapper)
    expect(sent()).toEqual([['description'], ['description']])
  })
})

it('warns while a private space stores its files on S3', async () => {
  vi.mocked(getSpace).mockResolvedValue({ ...space, visibility: 'private', backend_name: 'bunny' } as never)
  const wrapper = await render()
  const warning = 'These files can be opened by anyone on the internet with the link.'
  expect(wrapper.text()).toContain(warning)
  const select = storageSelect(wrapper)!
  for (const [storage, warns] of [['local', false], ['', false], ['bunny', true]] as const) {
    select.vm.$emit('update:modelValue', storage)
    await flushPromises()
    expect(wrapper.text().includes(warning), storage).toBe(warns)
  }
  const visibility = wrapper.findAll('select').find(element => element.element.value === 'private')!
  await visibility.setValue('public')
  expect(wrapper.text()).not.toContain(warning)
})

it('stores an uploaded category icon in the space', async () => {
  vi.mocked(listCategories).mockResolvedValue([{ slug: 'general', name: 'General', icon: null, color: null, post_count: 0 }] as never)
  const wrapper = await render()
  await wrapper.get('.cat-icon-btn').trigger('click')
  expect(wrapper.getComponent(MediaPickerModal).props('uploadSpace')).toBe('notes')
})

describe('making a space private on this page', () => {
  const warning = () => t('pages.spaceEditorPage.privateToS3Warning')
  const visibility = (wrapper: ReturnType<typeof mount>) => wrapper.findAll<HTMLSelectElement>('select')
    .find(select => [...select.element.options].some(option => option.value === 'private'))!
  const stored = (wrapper: ReturnType<typeof mount>) => storageSelect(wrapper)!.props('modelValue')

  async function pickStorage(wrapper: ReturnType<typeof mount>, name: string) {
    storageSelect(wrapper)!.vm.$emit('update:modelValue', name)
    await flushPromises()
  }

  async function renderSaved(backend_name: string | null, answered: string | null = null) {
    vi.mocked(getSpace).mockResolvedValue({ ...space, backend_name } as never)
    vi.mocked(updateSpace).mockResolvedValue({ ...space, visibility: 'private', backend_name: answered } as never)
    return render()
  }

  const sent = () => vi.mocked(updateSpace).mock.calls

  it('takes the S3 storage out of the field and leaves its removal to the server', async () => {
    const wrapper = await renderSaved('bunny')
    await visibility(wrapper).setValue('private')
    expect(stored(wrapper)).toBe('')
    expect(wrapper.text()).not.toContain(warning())
    await saveChanges(wrapper)
    expect(sent()).toEqual([['notes', { visibility: 'private' }]])
    expect(stored(wrapper)).toBe('')
  })

  it('warns and sends S3 picked after Private, also the storage that was saved', async () => {
    const wrapper = await renderSaved('bunny', 'bunny')
    await visibility(wrapper).setValue('private')
    await pickStorage(wrapper, 'bunny')
    expect(wrapper.text()).toContain(warning())
    await saveChanges(wrapper)
    expect(sent()).toEqual([['notes', { visibility: 'private', backend_name: 'bunny' }]])
    expect(stored(wrapper)).toBe('bunny')
  })

  it('takes out S3 picked before Private', async () => {
    const wrapper = await renderSaved(null)
    await pickStorage(wrapper, 'bunny')
    await visibility(wrapper).setValue('private')
    expect(stored(wrapper)).toBe('')
    await saveChanges(wrapper)
    expect(sent()).toEqual([['notes', { visibility: 'private' }]])
  })

  it('keeps a saved local storage when S3 replaced it in the form before Private', async () => {
    const wrapper = await renderSaved('local', 'local')
    await pickStorage(wrapper, 'bunny')
    await visibility(wrapper).setValue('private')
    expect(stored(wrapper)).toBe('local')
    await saveChanges(wrapper)
    expect(sent()).toEqual([['notes', { visibility: 'private' }]])
  })

  it('brings the storage back when the space is not made private after all', async () => {
    const wrapper = await renderSaved('bunny')
    await visibility(wrapper).setValue('private')
    await visibility(wrapper).setValue('public')
    expect(stored(wrapper)).toBe('bunny')
  })

  it('shows what the server stored after a save', async () => {
    vi.mocked(updateSpace).mockResolvedValue({ ...space, name: 'Diary', backend_name: 'local' } as never)
    const wrapper = await render()
    const name = wrapper.findAll<HTMLInputElement>('input').find(input => input.element.value === 'Notes')!
    await name.setValue('Diary ')
    await saveChanges(wrapper)
    expect(name.element.value).toBe('Diary')
    expect(stored(wrapper)).toBe('local')
  })
})
