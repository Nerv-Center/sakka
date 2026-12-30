import { afterEach, describe, expect, it, onTestFinished, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import ThemesPage, { BUILD_WAIT_MS } from './ThemesPage.vue'
import FilterBar from '@/components/ui/FilterBar.vue'
import PageHeader from '@/components/ui/PageHeader.vue'
import BaseModal from '@/components/ui/BaseModal.vue'
import AssignThemeModal from '@/components/theme/AssignThemeModal.vue'
import { deferred } from '@/composables/visual-post/test-fixtures'
import { createTheme, deleteTheme, getSettings, getThemeAssignments, listAdminSpaces, listThemes, waitForBuild } from '@/api/client'

vi.mock('@/api/client', () => ({
  listThemes: vi.fn(async () => ['codex', 'editorial', 'terminal', 'vanilla-base'].map(slug => ({ slug, templates: [] }))),
  getThemeAssignments: vi.fn(async () => [['default', 'vanilla-base']]),
  listAdminSpaces: vi.fn(async () => ['example', 'kyoto', 'release-notes', 'team-handbook'].map(slug => ({ slug, name: slug }))),
  createTheme: vi.fn(), deleteTheme: vi.fn(), importTheme: vi.fn(), exportTheme: vi.fn(), setThemeAssignment: vi.fn(),
  waitForBuild: vi.fn(async () => ({ status: 'ok', theme_exclusions: [] })),
  getSettings: vi.fn(async () => ({ config: { homepage_theme: 'vanilla-base', default_theme: 'vanilla-base' } })),
}))
enableAutoUnmount(afterEach)

async function render(attachTo?: HTMLElement) {
  const wrapper = mount(ThemesPage, { attachTo, global: {
    plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })],
    stubs: { ThemeThumbnail: true, AssignThemeModal: true, RouterLink: { props: ['to'], template: '<a :href="to"><slot /></a>' }, teleport: true },
  } })
  await flushPromises()
  return wrapper
}

function card(wrapper: VueWrapper, slug: string) {
  const match = wrapper.findAll('.theme-card').find(c => c.get('.theme-name').text() === slug)
  expect(match, `${slug} card`).toBeDefined()
  return match!
}

/** Press a card's footer button and return the dialog it opens. */
async function openDialog(wrapper: VueWrapper, slug: string, title: string) {
  await card(wrapper, slug).get(`button[title="${title}"]`).trigger('click')
  return wrapper.getComponent(BaseModal)
}

describe('theme gallery header', () => {
  // On a 390 px phone the header row has about 270 px for the title, the
  // count and both buttons, so the buttons must move to a row of their own.
  it('wraps the header and keeps Import and New Theme together on their own row', async () => {
    const wrapper = await render()
    expect(wrapper.getComponent(PageHeader).classes()).toContain('flex-wrap')
    const buttons = wrapper.findAll('button')
    const importButton = buttons.find(b => b.text() === 'Import')
    const newThemeButton = buttons.find(b => b.text() === 'New theme')
    expect(importButton).toBeDefined()
    expect(newThemeButton).toBeDefined()
    const actions = importButton!.element.parentElement!
    expect(newThemeButton!.element.parentElement).toBe(actions)
    expect(actions.classList).toContain('flex-wrap')
  })
})

describe('theme gallery search', () => {
  it('uses the shared FilterBar and keeps filtering case-insensitive and trimmed', async () => {
    const wrapper = await render()
    const filter = wrapper.getComponent(FilterBar)
    expect(filter.props('expandable')).toBe('never')
    const input = filter.get('input')
    expect(input.attributes('aria-label')).toBe('Search themes...')
    await input.setValue(' TERMinal ')
    expect(wrapper.findAll('.theme-name').map(el => el.text())).toEqual(['terminal'])
    await input.setValue('nothing')
    expect(wrapper.text()).toContain('No themes matching "nothing"')
    await input.setValue('')
    expect(wrapper.findAll('.theme-card')).toHaveLength(4)
  })
})

describe('theme space usage', () => {
  it('counts the spaces that use the default theme without their own assignment', async () => {
    const wrapper = await render()
    const defaultCard = card(wrapper, 'vanilla-base')
    expect(defaultCard.get('.theme-spaces').text()).toBe('4 spaces, by default')
    expect(defaultCard.get('.theme-meta').text()).toContain('4 spaces')
    expect(card(wrapper, 'codex').get('.theme-spaces').text()).toBe('No spaces')
  })

  it('separates assigned spaces from spaces on the default theme', async () => {
    vi.mocked(getThemeAssignments).mockResolvedValueOnce([
      ['default', 'vanilla-base'], ['space.example', 'terminal'], ['space.release-notes', 'vanilla-base'],
    ])
    const wrapper = await render()
    const defaultCard = card(wrapper, 'vanilla-base')
    expect(defaultCard.get('.theme-spaces').text()).toBe('3 spaces, 2 by default')
    expect(defaultCard.get('.theme-meta').text()).toContain('3 spaces')
    expect(card(wrapper, 'terminal').get('.theme-spaces').text()).toBe('example')
  })

  // The homepage renders with the theme Settings, Appearance sets; a homepage
  // assignment row is never read.
  it('marks the homepage theme from the settings, not from an assignment', async () => {
    vi.mocked(getThemeAssignments).mockResolvedValueOnce([['default', 'vanilla-base'], ['homepage', 'codex']])
    vi.mocked(getSettings).mockResolvedValueOnce({ config: { homepage_theme: 'terminal' } } as unknown as Awaited<ReturnType<typeof getSettings>>)
    const wrapper = await render()
    const badges = (slug: string) => card(wrapper, slug).findAll('.theme-badge').map(b => b.text())
    expect(badges('terminal')).toContain('Homepage')
    expect(badges('codex')).not.toContain('Homepage')
  })

  it('names a single space on the default theme in the singular', async () => {
    vi.mocked(listAdminSpaces).mockResolvedValueOnce([{ slug: 'solo', name: 'Solo' }])
    const wrapper = await render()
    expect(card(wrapper, 'vanilla-base').get('.theme-spaces').text()).toBe('1 space, by default')
  })
})

describe('theme gallery after a changed assignment', () => {
  type Assignments = Awaited<ReturnType<typeof getThemeAssignments>>
  function change(wrapper: VueWrapper) {
    const answer = deferred<Assignments>()
    vi.mocked(getThemeAssignments).mockReturnValueOnce(answer.promise)
    wrapper.getComponent(AssignThemeModal).vm.$emit('changed')
    return answer
  }
  async function renderAssigned() {
    vi.mocked(getThemeAssignments).mockResolvedValueOnce([['space.kyoto', 'terminal']])
    const wrapper = await render()
    await card(wrapper, 'terminal').get('button[title="Assign theme"]').trigger('click')
    return wrapper
  }
  const terminalSpaces = (wrapper: VueWrapper) => card(wrapper, 'terminal').get('.theme-spaces').text()

  it('shows the newest of two reloads that answer in reverse order', async () => {
    const wrapper = await renderAssigned()
    const older = change(wrapper)
    change(wrapper).resolve([['space.example', 'terminal']])
    await flushPromises()
    older.resolve([])
    await flushPromises()
    expect(terminalSpaces(wrapper)).toBe('example')
  })

  it('keeps the assignments and shows the error when the reload fails', async () => {
    const wrapper = await renderAssigned()
    change(wrapper).reject(new Error('server unreachable'))
    await flushPromises()
    expect(terminalSpaces(wrapper)).toBe('kyoto')
    expect(wrapper.text()).toContain('server unreachable')
  })

  it('drops the error of a failed reload once a reload succeeds', async () => {
    const wrapper = await renderAssigned()
    change(wrapper).reject(new Error('server unreachable'))
    await flushPromises()
    change(wrapper).resolve([])
    await flushPromises()
    expect(wrapper.text()).not.toContain('server unreachable')
  })

  it('does not report the failure of an older reload', async () => {
    const wrapper = await renderAssigned()
    const older = change(wrapper)
    change(wrapper).resolve([])
    older.reject(new Error('server unreachable'))
    await flushPromises()
    expect(wrapper.text()).not.toContain('server unreachable')
  })
})

describe('theme duplicate', () => {
  // A duplicate must look like the theme it copies, edits included, and the
  // edits are stored on the server, not in the theme files.
  it('asks the server to copy the theme settings too', async () => {
    vi.mocked(createTheme).mockResolvedValueOnce({ slug: 'terminal-copy', templates: [] })
    const wrapper = await render()
    const modal = await openDialog(wrapper, 'terminal', 'Duplicate')
    expect(modal.get('h2').text()).toBe('Duplicate the theme “terminal”')
    expect(modal.get('label').text()).toBe('Name')
    expect(modal.get<HTMLInputElement>('input').element.value).toBe('terminal-copy')
    await modal.get('input').setValue('  Night terminal ')
    await modal.get('form').trigger('submit')
    await flushPromises()
    expect(createTheme).toHaveBeenCalledWith({ name: 'Night terminal', from: 'terminal', copy_settings: true })
    expect(wrapper.findComponent(BaseModal).exists()).toBe(false)
    expect(wrapper.findAll('.theme-name').map(el => el.text())).toContain('terminal-copy')
  })

  it('needs a name', async () => {
    vi.mocked(createTheme).mockClear()
    const wrapper = await render()
    const modal = await openDialog(wrapper, 'terminal', 'Duplicate')
    await modal.get('input').setValue('   ')
    expect(modal.get('button[type="submit"]').attributes('disabled')).toBeDefined()
    await modal.get('form').trigger('submit')
    expect(createTheme).not.toHaveBeenCalled()
  })

  it('stays open with the error when the copy is not created', async () => {
    vi.mocked(createTheme).mockRejectedValueOnce(new Error("Theme 'codex' already exists"))
    const wrapper = await render()
    const modal = await openDialog(wrapper, 'terminal', 'Duplicate')
    await modal.get('input').setValue('codex')
    await modal.get('form').trigger('submit')
    await flushPromises()
    expect(wrapper.getComponent(BaseModal).text()).toContain("Theme 'codex' already exists")
    expect(modal.get<HTMLInputElement>('input').element.value).toBe('codex')
  })
})

describe('theme delete', () => {
  it('asks first, naming the theme and what is lost, and removes the card after', async () => {
    vi.mocked(deleteTheme).mockClear()
    const wrapper = await render()
    const modal = await openDialog(wrapper, 'terminal', 'Delete')
    expect(modal.get('h2').text()).toBe('Delete the theme “terminal”?')
    expect(modal.findAll('p').map(p => p.text())).toEqual(['Its files and saved changes are deleted.', 'This cannot be undone.'])
    expect(deleteTheme).not.toHaveBeenCalled()
    expect(modal.get('[data-testid="confirm-modal-confirm"]').text()).toBe('Delete')
    await modal.get('[data-testid="confirm-modal-confirm"]').trigger('click')
    await flushPromises()
    expect(deleteTheme).toHaveBeenCalledExactlyOnceWith('terminal')
    expect(wrapper.findComponent(BaseModal).exists()).toBe(false)
    expect(wrapper.findAll('.theme-name').map(el => el.text())).not.toContain('terminal')
  })

  // The pressed button goes with the theme's card.
  it('moves the focus to the search field after a delete', async () => {
    const wrapper = await render(document.body)
    card(wrapper, 'terminal').get<HTMLButtonElement>('button[title="Delete"]').element.focus()
    const modal = await openDialog(wrapper, 'terminal', 'Delete')
    await modal.get('[data-testid="confirm-modal-confirm"]').trigger('click')
    await flushPromises()
    expect(document.activeElement === wrapper.getComponent(FilterBar).get('input').element).toBe(true)
  })

  it('moves the focus to New theme when too few themes are left for a search field', async () => {
    vi.mocked(listThemes).mockResolvedValueOnce(['harbour', 'terminal', 'vanilla-base'].map(slug => ({ slug, templates: [] })) as never)
    const wrapper = await render(document.body)
    card(wrapper, 'terminal').get<HTMLButtonElement>('button[title="Delete"]').element.focus()
    const modal = await openDialog(wrapper, 'terminal', 'Delete')
    await modal.get('[data-testid="confirm-modal-confirm"]').trigger('click')
    await flushPromises()
    expect(wrapper.findComponent(FilterBar).exists()).toBe(false)
    const button = wrapper.getComponent(PageHeader).get('button.btn-primary').element
    expect(document.activeElement === button).toBe(true)
  })

  it('deletes nothing on Cancel', async () => {
    vi.mocked(deleteTheme).mockClear()
    const wrapper = await render()
    const modal = await openDialog(wrapper, 'terminal', 'Delete')
    await modal.get('[data-testid="confirm-modal-cancel"]').trigger('click')
    expect(wrapper.findComponent(BaseModal).exists()).toBe(false)
    expect(deleteTheme).not.toHaveBeenCalled()
  })

  it('stays open with the error when the theme is not deleted', async () => {
    vi.mocked(deleteTheme).mockRejectedValueOnce(new Error("Theme 'terminal' is in use by the login page."))
    const wrapper = await render()
    const modal = await openDialog(wrapper, 'terminal', 'Delete')
    await modal.get('[data-testid="confirm-modal-confirm"]').trigger('click')
    await flushPromises()
    expect(wrapper.getComponent(BaseModal).get('[role="alert"]').text()).toBe("Theme 'terminal' is in use by the login page.")
    expect(card(wrapper, 'terminal').exists()).toBe(true)
  })
})

describe('theme create', () => {
  // A theme based on another must look like it does now, edits included.
  it('copies the base theme settings', async () => {
    vi.mocked(createTheme).mockResolvedValueOnce({ slug: 'harbour', templates: [] })
    const wrapper = await render()
    await wrapper.findAll('button').find(b => b.text() === 'New theme')!.trigger('click')
    const modal = wrapper.getComponent(BaseModal)
    await modal.get('input[type="text"]').setValue('Harbour')
    await modal.findAll('button').find(b => b.text() === 'Create')!.trigger('click')
    await flushPromises()
    expect(createTheme).toHaveBeenCalledWith({ name: 'Harbour', from: undefined, copy_settings: true })
  })
})

describe('theme create that fails', () => {
  const pageButton = (wrapper: VueWrapper) => wrapper.getComponent(PageHeader).findAll('button').at(-1)!
  const button = (wrapper: VueWrapper, text: string) => wrapper.getComponent(BaseModal).findAll('button').find(b => b.text() === text)!

  async function startCreate() {
    const answer = deferred<Awaited<ReturnType<typeof createTheme>>>()
    vi.mocked(createTheme).mockClear()
    vi.mocked(createTheme).mockReturnValueOnce(answer.promise)
    const wrapper = await render()
    await pageButton(wrapper).trigger('click')
    const name = wrapper.getComponent(BaseModal).get('input[type="text"]')
    await name.setValue('Codex')
    await name.trigger('keydown', { key: 'Enter' })
    return { wrapper, name, answer }
  }

  it('shows the error in the dialog and keeps the name', async () => {
    const { wrapper, answer } = await startCreate()
    answer.reject(new Error("Theme 'codex' already exists"))
    await flushPromises()
    const modal = wrapper.getComponent(BaseModal)
    expect(modal.get('[role="alert"]').text()).toContain("Theme 'codex' already exists")
    expect(modal.get<HTMLInputElement>('input[type="text"]').element.value).toBe('Codex')
    expect(wrapper.get('.theme-gallery').text()).not.toContain('already exists')
  })

  it('cannot be closed or sent again while the request runs', async () => {
    const { wrapper, name, answer } = await startCreate()
    expect(wrapper.getComponent(BaseModal).props('dismissible')).toBe(false)
    expect(button(wrapper, 'Cancel').attributes('disabled')).toBeDefined()
    await name.trigger('keydown', { key: 'Enter' })
    expect(createTheme).toHaveBeenCalledOnce()
    answer.reject(new Error('disk full'))
    await flushPromises()
    expect(wrapper.getComponent(BaseModal).props('dismissible')).toBe(true)
    expect(button(wrapper, 'Cancel').attributes('disabled')).toBeUndefined()
  })

  it('opens again without the old error and name, ready to type', async () => {
    const { wrapper, answer } = await startCreate()
    answer.reject(new Error('disk full'))
    await flushPromises()
    await button(wrapper, 'Cancel').trigger('click')
    await pageButton(wrapper).trigger('click')
    const modal = wrapper.getComponent(BaseModal)
    expect(modal.find('[role="alert"]').exists()).toBe(false)
    expect(modal.get<HTMLInputElement>('input[type="text"]').element.value).toBe('')
    expect(modal.props('initialFocus')).toBe('input')
  })

  it('names its fields after their labels', async () => {
    const wrapper = await render()
    await pageButton(wrapper).trigger('click')
    const modal = wrapper.getComponent(BaseModal)
    const label = modal.findAll('label').find(l => l.text() === 'Name')!
    expect(label.attributes('for')).toBe(modal.get('input[type="text"]').attributes('id'))
    expect(label.attributes('for')).toBeTruthy()
  })

  it('keeps the name of the page button while the dialog is open', async () => {
    const wrapper = await render()
    await pageButton(wrapper).trigger('click')
    expect(pageButton(wrapper).text()).toBe('New theme')
  })
})

describe('theme build after create', () => {
  // The server answers before the rebuild that publishes the new theme's
  // stylesheet finishes; the gallery waits for it and reports a failure.
  async function createHarbour() {
    const wrapper = await render()
    await wrapper.findAll('button').find(b => b.text() === 'New theme')!.trigger('click')
    const modal = wrapper.getComponent(BaseModal)
    await modal.get('input[type="text"]').setValue('Harbour')
    await modal.findAll('button').find(b => b.text() === 'Create')!.trigger('click')
    await flushPromises()
    return wrapper
  }

  it('waits for the rebuild the create started', async () => {
    vi.mocked(createTheme).mockResolvedValueOnce({ slug: 'harbour', templates: [], build_id: 'build-3' })
    const wrapper = await createHarbour()
    expect(waitForBuild).toHaveBeenCalledWith('build-3')
    expect(wrapper.findAll('.theme-name').map(el => el.text())).toContain('harbour')
  })

  it('shows a failed rebuild as an error and keeps the new theme', async () => {
    vi.mocked(createTheme).mockResolvedValueOnce({ slug: 'harbour', templates: [], build_id: 'build-4' })
    vi.mocked(waitForBuild).mockRejectedValueOnce(new Error('Build failed. Check the server logs.'))
    const wrapper = await createHarbour()
    expect(wrapper.text()).toContain('Build failed. Check the server logs.')
    expect(wrapper.findAll('.theme-name').map(el => el.text())).toContain('harbour')
  })

  /** The card of `slug`, and whether it opens the theme. */
  function cardOf(wrapper: VueWrapper, slug: string) {
    const name = wrapper.findAll('.theme-name').find(el => el.text() === slug)!
    const link = name.element.closest('a, [aria-disabled]')!
    return { building: link.textContent!.includes('Building'), opens: link.tagName === 'A' }
  }

  it('closes the dialog at once and shows the card as building until its build lands', async () => {
    let finish!: () => void
    vi.mocked(createTheme).mockResolvedValueOnce({ slug: 'harbour', templates: [], build_id: 'build-5' })
    vi.mocked(waitForBuild).mockReturnValueOnce(new Promise(resolve => {
      finish = () => resolve({ status: 'ok', theme_exclusions: [] })
    }))
    const wrapper = await createHarbour()

    expect(wrapper.findComponent(BaseModal).exists()).toBe(false)
    expect(wrapper.findAll('button').find(b => b.text() === 'New theme')!.attributes('disabled')).toBeUndefined()
    expect(cardOf(wrapper, 'harbour')).toEqual({ building: true, opens: false })

    finish()
    await flushPromises()
    expect(cardOf(wrapper, 'harbour')).toEqual({ building: false, opens: true })
  })

  it('stops waiting after a time limit, shows an error and opens the card again', async () => {
    vi.useFakeTimers()
    onTestFinished(() => { vi.useRealTimers() })
    vi.mocked(createTheme).mockResolvedValueOnce({ slug: 'harbour', templates: [], build_id: 'build-6' })
    vi.mocked(waitForBuild).mockReturnValueOnce(new Promise(() => {}))
    const wrapper = await createHarbour()
    expect(cardOf(wrapper, 'harbour').building).toBe(true)

    await vi.advanceTimersByTimeAsync(BUILD_WAIT_MS)
    await flushPromises()

    expect(wrapper.text()).toContain('The build for harbour did not finish in time')
    expect(cardOf(wrapper, 'harbour')).toEqual({ building: false, opens: true })
  })
})

/** Buttons whose name (text, title or aria-label) mentions "default". */
function defaultButtons(wrapper: VueWrapper) {
  return wrapper.findAll('button').filter(b =>
    [b.text(), b.attributes('title'), b.attributes('aria-label')].some(name => /default/i.test(name ?? '')))
}

describe('theme gallery site default', () => {
  // The site default theme is set in Settings, Appearance only.
  it('has no Make default action and labels the settings default as Site default', async () => {
    vi.mocked(getSettings).mockResolvedValueOnce({ config: { homepage_theme: 'terminal', default_theme: 'editorial' } } as unknown as Awaited<ReturnType<typeof getSettings>>)
    const wrapper = await render()
    expect(defaultButtons(wrapper)).toHaveLength(0)
    const label = (slug: string) => card(wrapper, slug).findAll('a.theme-site-default')
    expect(label('editorial').map(a => [a.text(), a.attributes('href')])).toEqual([['Instance default', '/admin/settings/appearance']])
    for (const slug of ['codex', 'terminal', 'vanilla-base']) expect(label(slug), slug).toHaveLength(0)
  })

  // A link inside a link is invalid HTML; browsers split it and the
  // inner one can end up outside the card.
  it('puts no link inside another link', async () => {
    vi.mocked(getSettings).mockResolvedValueOnce({ config: { homepage_theme: 'terminal', default_theme: 'editorial' } } as unknown as Awaited<ReturnType<typeof getSettings>>)
    const wrapper = await render()
    expect(wrapper.findAll('a.theme-site-default')).toHaveLength(1)
    expect(wrapper.findAll('a a')).toHaveLength(0)
    expect(wrapper.findAll('a button')).toHaveLength(0)
  })
})

describe('theme gallery with no themes', () => {
  it('shows the rail icon above one empty line', async () => {
    vi.mocked(listThemes).mockResolvedValueOnce([])
    const wrapper = await render()
    expect(wrapper.text()).toContain('No themes yet.')
    expect(wrapper.find('.i-carbon-paint-brush.text-3xl').exists()).toBe(true)
    expect(wrapper.find('.theme-card').exists()).toBe(false)
  })
})
