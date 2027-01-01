import { describe, it, expect, vi, beforeEach } from 'vitest'
import { shallowMount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { defineComponent, h, nextTick, ref, type Ref } from 'vue'
import CoverBlock from '@/components/editor/CoverBlock.vue'
import EditorMetaRail from '@/components/editor/EditorMetaRail.vue'
import ImageEditPopover from '@/components/editor/ImageEditPopover.vue'
import LicenseBlock from '@/components/editor/LicenseBlock.vue'
import ManuscriptHead from '@/components/editor/ManuscriptHead.vue'
import NoteHead from '@/components/editor/NoteHead.vue'
import WikiPageHead from '@/components/editor/WikiPageHead.vue'
import EditorDocument from './EditorDocument.vue'

// usePostEditor owns the whole editor; the page template only needs the values
// it reads. Unlisted names resolve to empty refs so the template renders.
const state = vi.hoisted(() => ({ overrides: {} as Record<string, unknown> }))

vi.mock('./usePostEditor', () => ({
  usePostEditor: () =>
    new Proxy(state.overrides, {
      get: (target, key: string) => (key in target ? target[key] : ref(null)),
    }),
}))

const otherUser = await vi.hoisted(async () => {
  const { ref } = await import('vue')
  return { blocked: ref(false) }
})
vi.mock('@/composables/useOtherUser', () => ({ useOtherUser: () => otherUser }))

// Renders its slot only while open, so exactly the visible layout's rail mounts.
const SidebarStub = defineComponent({
  name: 'EditorSidebar',
  props: { open: Boolean },
  setup: (props, { slots }) => () => (props.open ? h('div', slots.default?.()) : null),
})

let openDialog: Ref<string | null>
let handleRenameSlugFromRail: ReturnType<typeof vi.fn>
let handleDelete: ReturnType<typeof vi.fn>

function mountLayout(placement: 'pinned' | 'inline' | 'floating', side: 'left' | 'right', extra: Record<string, unknown> = {}) {
  state.overrides = {
    isLiveMode: ref(true),
    showRightRail: ref(true),
    focusMode: ref(false),
    hasLeftNavigator: ref(false),
    loading: ref(false),
    activeTab: ref('editor'),
    outlinePlacement: ref(placement),
    outlineSide: ref(side),
    body: ref(''),
    license: ref(null),
    head: ref({ status: 'draft', publishedAt: '' }),
    es: { siteConfig: ref(null) },
    slugInfoMap: ref(new Map()),
    cursorLine: ref(0),
    selectedSpace: ref('s'),
    effectiveSlug: ref('p'),
    openDialog,
    handleRenameSlugFromRail,
    handleDelete,
    historyEntries: ref([]),
    t: (k: string) => k,
    ...extra,
  }
  return shallowMount(EditorDocument, {
    global: {
      plugins: [createI18n({ legacy: false, locale: 'en' })],
      stubs: { EditorSidebar: SidebarStub, EditorDialog: { template: '<div><slot /></div>' }, Teleport: true },
    },
  })
}

describe('EditorDocument meta rail actions', () => {
  beforeEach(() => {
    // Unlisted state is null, which trips prop-type warnings on unrelated children.
    vi.spyOn(console, 'warn').mockImplementation(() => {})
    openDialog = ref(null)
    handleRenameSlugFromRail = vi.fn()
    handleDelete = vi.fn()
  })

  const layouts: Array<['pinned' | 'inline' | 'floating', 'left' | 'right']> = [
    ['pinned', 'left'],
    ['pinned', 'right'],
    ['inline', 'left'],
    ['inline', 'right'],
    ['floating', 'right'],
  ]

  it.each(layouts)('wires rename, licence and delete in the %s/%s layout', (placement, side) => {
    const wrapper = mountLayout(placement, side)
    const rails = wrapper.findAllComponents(EditorMetaRail)
    expect(rails).toHaveLength(1)
    const rail = rails[0]!

    rail.vm.$emit('rename-slug', 'new-slug')
    expect(handleRenameSlugFromRail).toHaveBeenCalledTimes(1)

    rail.vm.$emit('change-license')
    expect(openDialog.value).toBe('license')

    rail.vm.$emit('delete')
    expect(handleDelete).toHaveBeenCalledTimes(1)
  })
})

it('takes no input in the page, its floating rail and its dialogs while the block of the post ends', async () => {
  vi.spyOn(console, 'warn').mockImplementation(() => {})
  const endingBlock = ref(false)
  openDialog = ref('license')
  const wrapper = mountLayout('floating', 'right', { endingBlock, isNotesMode: ref(true) })
  const closed = () => [
    wrapper.getComponent(NoteHead), wrapper.getComponent(EditorMetaRail), wrapper.getComponent(LicenseBlock),
  ].map(part => part.element.closest('[inert]') !== null)
  expect(closed()).toEqual([false, false, false])
  endingBlock.value = true
  await nextTick()
  expect(closed()).toEqual([true, true, true])
  openDialog.value = 'cover'
  await nextTick()
  expect(wrapper.getComponent(CoverBlock).element.closest('[inert]')).not.toBeNull()
})

it('closes the image settings over the page to input while the block of the post ends', async () => {
  vi.spyOn(console, 'warn').mockImplementation(() => {})
  const endingBlock = ref(false)
  const popover = mountLayout('pinned', 'right', {
    endingBlock, previewVisible: ref(true), imageEditorIsDocked: ref(false), editingImage: ref({ params: { filename: 'a.png' } }),
  }).getComponent(ImageEditPopover)
  expect(popover.props('inert')).toBe(false)
  endingBlock.value = true
  await nextTick()
  expect(popover.props('inert')).toBe(true)
})

it('tells each head when the post is changed only in part', () => {
  vi.spyOn(console, 'warn').mockImplementation(() => {})
  const heads = [[NoteHead, { isNotesMode: ref(true) }], [WikiPageHead, { isWikiMode: ref(true), wikiContributors: ref([]) }], [ManuscriptHead, {}]] as const
  for (const [head, mode] of heads) {
    const limited = (value: boolean) => mountLayout('pinned', 'right', { ...mode, limitedEditing: ref(value) }).getComponent(head as typeof NoteHead).props('limited')
    expect([limited(true), limited(false)]).toEqual([true, false])
  }
})

it('gives the manuscript head the time of a blocked schedule only', () => {
  vi.spyOn(console, 'warn').mockImplementation(() => {})
  const publishAt = '2026-12-26T09:00:00Z'
  const blockedTime = (blocked: boolean) => {
    const wrapper = mountLayout('pinned', 'right', { publishAt: ref(null), blockedTime: ref(publishAt), scheduleBlocked: ref(blocked) })
    return wrapper.getComponent(ManuscriptHead).props('blockedTime')
  }
  expect([blockedTime(true), blockedTime(false)]).toEqual([publishAt, null])
})

it('cannot save while another user is signed in', async () => {
  const wrapper = mountLayout('pinned', 'right', { canSave: ref(true) })
  const canSave = () => wrapper.findComponent({ name: 'EditorTabStrip' }).props('canSave')
  expect(canSave()).toBe(true)
  otherUser.blocked.value = true
  await nextTick()
  expect(canSave()).toBe(false)
  otherUser.blocked.value = false
})
