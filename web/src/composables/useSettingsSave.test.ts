import { describe, it, expect, vi } from 'vitest'
import { ref, defineComponent, h, nextTick, type Ref } from 'vue'
import { mount, flushPromises, config } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import { provideSettingsSave, useSettingsSave } from './useSettingsSave'
import type { SpaceInfo } from '@/api/types'

// provideSettingsSave calls onBeforeRouteLeave — stub the router so the
// test doesn't need a full router installation.
vi.mock('vue-router', () => ({
  onBeforeRouteLeave: vi.fn(),
}))

// Only needed for the real-PresentationSection regression describe block
// below — harmless for the synthetic-child tests above, which never touch
// i18n or the API client.
config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]

vi.mock('@/api/client', () => ({
  updateSpaceSettings: vi.fn().mockResolvedValue({}),
  listRemixesForFile: vi.fn().mockResolvedValue([]),
  getSpace: vi.fn(),
}))

import { getSpace, updateSpaceSettings } from '@/api/client'
import PresentationSection from '@/kanri/settings/PresentationSection.vue'

/** A child component that registers into the ambient settings-save context,
 * exactly like a real settings tab / surface calling useSettingsSave(). */
function makeChild(dirty: Ref<boolean>, saveFn: () => Promise<void>, discardFn?: () => Promise<void>) {
  return defineComponent({
    setup() {
      useSettingsSave(dirty, saveFn, discardFn)
      return () => h('div')
    },
  })
}

/** Mount a provider component wrapping the given (always-present) children
 * and return both the context it creates and the wrapper. */
function mountHarness(children: ReturnType<typeof makeChild>[]) {
  let ctx: ReturnType<typeof provideSettingsSave> | undefined
  const Harness = defineComponent({
    setup() {
      ctx = provideSettingsSave()
      return () => h('div', children.map(C => h(C)))
    },
  })
  const wrapper = mount(Harness)
  return { wrapper, get ctx() { return ctx! } }
}

describe('provideSettingsSave — single child (existing SettingsPage/BotProtectionPage usage)', () => {
  it('isDirty is false when no child is registered', () => {
    const { ctx } = mountHarness([])
    expect(ctx.isDirty.value).toBe(false)
  })

  it('isDirty reflects the registered child ref', async () => {
    const childDirty = ref(false)
    const { ctx } = mountHarness([makeChild(childDirty, async () => {})])
    expect(ctx.isDirty.value).toBe(false)
    childDirty.value = true
    await nextTick()
    expect(ctx.isDirty.value).toBe(true)
  })

  it('isDirty returns false after the child unmounts (unregisters)', async () => {
    const childDirty = ref(true)
    const showChild = ref(true)
    let ctx: ReturnType<typeof provideSettingsSave> | undefined
    const Child = makeChild(childDirty, async () => {})
    const Harness = defineComponent({
      setup() {
        ctx = provideSettingsSave()
        return () => h('div', showChild.value ? [h(Child)] : [])
      },
    })
    mount(Harness)
    expect(ctx!.isDirty.value).toBe(true)

    showChild.value = false
    await nextTick()
    expect(ctx!.isDirty.value).toBe(false)
  })

  // Regression: the plain-`let childDirty` bug (a plain, non-reactive Map
  // in the multi-registrant version would fail the same way). When isDirty
  // is evaluated BEFORE a child registers, a computed with no structural
  // dependency on the registry caches `false` permanently — later
  // registration never invalidates it, breaking the Save button and the
  // route-leave guard for every settings tab.
  it('isDirty tracks a child registered AFTER first read (late registration)', async () => {
    const showLate = ref(false)
    const lateDirty = ref(true)
    let ctx: ReturnType<typeof provideSettingsSave> | undefined
    const LateChild = makeChild(lateDirty, async () => {})
    const Harness = defineComponent({
      setup() {
        ctx = provideSettingsSave()
        return () => h('div', showLate.value ? [h(LateChild)] : [])
      },
    })
    mount(Harness)

    // Prime the computed cache while no child is registered.
    expect(ctx!.isDirty.value).toBe(false)

    // Register a (pre-dirty) child after the first read — simulates a
    // RouterView tab swap where the new tab registers after SettingsPage
    // has already rendered (and thus already read isDirty at least once).
    showLate.value = true
    await nextTick()

    // Must return true — a version with no structural dependency on the
    // registry would have cached `false` from the read above.
    expect(ctx!.isDirty.value).toBe(true)
  })
})

describe('provideSettingsSave — multi-registrant (SettingsSurface + PresentationSection)', () => {
  it('isDirty is true when either child is dirty, false when both are clean', async () => {
    const dirtyA = ref(false)
    const dirtyB = ref(false)
    const { ctx } = mountHarness([
      makeChild(dirtyA, async () => {}),
      makeChild(dirtyB, async () => {}),
    ])
    expect(ctx.isDirty.value).toBe(false)

    dirtyA.value = true
    await nextTick()
    expect(ctx.isDirty.value).toBe(true)

    dirtyA.value = false
    await nextTick()
    expect(ctx.isDirty.value).toBe(false)

    dirtyB.value = true
    await nextTick()
    expect(ctx.isDirty.value).toBe(true)
  })

  it('save() calls only dirty children\'s saveFns', async () => {
    const dirtyA = ref(true)
    const dirtyB = ref(false)
    const saveA = vi.fn(async () => {})
    const saveB = vi.fn(async () => {})
    const { ctx } = mountHarness([makeChild(dirtyA, saveA), makeChild(dirtyB, saveB)])

    await ctx.save()

    expect(saveA).toHaveBeenCalledTimes(1)
    expect(saveB).not.toHaveBeenCalled()
    expect(ctx.saveStatus.value).toBe('saved')
  })

  it('a rejecting saveFn sets saveStatus to error, but the other dirty child is still saved', async () => {
    const dirtyA = ref(true)
    const dirtyB = ref(true)
    const saveA = vi.fn(async () => { throw new Error('boom') })
    const saveB = vi.fn(async () => {})
    const { ctx } = mountHarness([makeChild(dirtyA, saveA), makeChild(dirtyB, saveB)])

    await ctx.save()

    expect(saveA).toHaveBeenCalledTimes(1)
    expect(saveB).toHaveBeenCalledTimes(1)
    expect(ctx.saveStatus.value).toBe('error')
    expect(ctx.error.value).toBe('boom')
  })

  it('a clean child never has its saveFn invoked, even when the other child fails', async () => {
    const dirtyA = ref(true)
    const dirtyB = ref(false)
    const saveA = vi.fn(async () => { throw new Error('boom') })
    const saveB = vi.fn(async () => {})
    const { ctx } = mountHarness([makeChild(dirtyA, saveA), makeChild(dirtyB, saveB)])

    await ctx.save()

    expect(saveB).not.toHaveBeenCalled()
    expect(ctx.saveStatus.value).toBe('error')
  })

  it('unregistering one child (unmount) removes its dirty contribution, leaving the other intact', async () => {
    const dirtyA = ref(true)
    const dirtyB = ref(false)
    const showA = ref(true)
    let ctx: ReturnType<typeof provideSettingsSave> | undefined
    const ChildA = makeChild(dirtyA, async () => {})
    const ChildB = makeChild(dirtyB, async () => {})
    const Harness = defineComponent({
      setup() {
        ctx = provideSettingsSave()
        return () => h('div', [
          ...(showA.value ? [h(ChildA)] : []),
          h(ChildB),
        ])
      },
    })
    mount(Harness)
    expect(ctx!.isDirty.value).toBe(true)

    showA.value = false
    await nextTick()
    expect(ctx!.isDirty.value).toBe(false)

    dirtyB.value = true
    await nextTick()
    expect(ctx!.isDirty.value).toBe(true)
  })

  it('discard() calls every dirty child\'s discardFn and skips clean or discard-less children', async () => {
    const dirtyA = ref(true)
    const dirtyB = ref(true)
    const dirtyC = ref(false)
    const discardA = vi.fn(async () => {})
    const discardC = vi.fn(async () => {})
    const { ctx } = mountHarness([
      makeChild(dirtyA, async () => {}, discardA),
      // B is dirty but registers no discardFn — must be skipped, not throw.
      makeChild(dirtyB, async () => {}),
      makeChild(dirtyC, async () => {}, discardC),
    ])

    await ctx.discard()

    expect(discardA).toHaveBeenCalledTimes(1)
    expect(discardC).not.toHaveBeenCalled() // C is clean
  })
})

describe('provideSettingsSave — regression: a real PresentationSection registrant must fully clear on discard', () => {
  // A synthetic makeChild() with a hand-rolled discardFn can only prove the
  // SWEEP logic works — it can't prove a real registrant's own discardFn
  // actually resets its own state, because the test writes that reset by
  // hand. PresentationSection used to call useSettingsSave(isDirty, save)
  // with no third argument, so discard() reverted SettingsSurface but left
  // PresentationSection's edits (and the footer) dirty forever. Mount the
  // real component as one registrant, alongside a synthetic dirty child
  // standing in for SettingsSurface, and confirm discard() clears both.
  function makeSpace(over: Record<string, unknown> = {}): SpaceInfo {
    return { slug: 'docs', name: 'Docs', space_type: 'blog', visibility: 'public', ...over } as SpaceInfo
  }

  it('discard() reverts the real PresentationSection field and clears combined isDirty alongside another dirty child', async () => {
    // load() now re-fetches via getSpace() (see PresentationSection.vue) —
    // resolve it to the same card_label as the space prop below, since this
    // test is about the multi-registrant sweep, not the prop/fetch split
    // (that gap has its own regression test in PresentationSection.test.ts).
    vi.mocked(getSpace).mockResolvedValue(makeSpace({ card_label: 'Original Kicker' }))

    const otherDirty = ref(true)
    const otherDiscard = vi.fn(async () => { otherDirty.value = false })

    let ctx: ReturnType<typeof provideSettingsSave> | undefined
    const Harness = defineComponent({
      setup() {
        ctx = provideSettingsSave()
        return () => h('div', [
          h(PresentationSection, { space: makeSpace({ card_label: 'Original Kicker' }) }),
          h(makeChild(otherDirty, async () => {}, otherDiscard)),
        ])
      },
    })
    const wrapper = mount(Harness, {
      global: {
        stubs: {
          MediaPickerModal: true,
          RouterLink: { template: '<a><slot /></a>' },
          ColorSeedInput: true,
        },
      },
    })
    await flushPromises()

    await wrapper.find('[data-testid="presentation-card-label"]').setValue('Edited Kicker')
    await flushPromises()
    expect(ctx!.isDirty.value).toBe(true)

    await ctx!.discard()
    await flushPromises()

    expect(otherDiscard).toHaveBeenCalledTimes(1)
    const labelEl = wrapper.find('[data-testid="presentation-card-label"]').element as HTMLInputElement
    expect(labelEl.value).toBe('Original Kicker')
    expect(otherDirty.value).toBe(false)
    expect(ctx!.isDirty.value).toBe(false)
    // Discard must not save — it reloads local state only.
    expect(vi.mocked(updateSpaceSettings)).not.toHaveBeenCalled()
  })
})
