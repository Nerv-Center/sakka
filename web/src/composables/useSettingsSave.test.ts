import { describe, it, expect, vi } from 'vitest'
import { ref, defineComponent, h } from 'vue'
import { mount } from '@vue/test-utils'
import { provideSettingsSave } from './useSettingsSave'

// provideSettingsSave calls onBeforeRouteLeave — stub the router so the
// test doesn't need a full router installation.
vi.mock('vue-router', () => ({
  onBeforeRouteLeave: vi.fn(),
}))

/** Mount a minimal provider component and return the context it creates. */
function mountProvider() {
  let ctx: ReturnType<typeof provideSettingsSave> | undefined
  const Provider = defineComponent({
    setup() {
      ctx = provideSettingsSave()
      return () => h('div')
    },
  })
  mount(Provider)
  return ctx!
}

describe('provideSettingsSave', () => {
  it('isDirty is false when no child is registered', () => {
    const ctx = mountProvider()
    expect(ctx.isDirty.value).toBe(false)
  })

  it('isDirty reflects the registered child ref', () => {
    const ctx = mountProvider()
    const childDirty = ref(false)
    ctx.register(childDirty, async () => {})
    expect(ctx.isDirty.value).toBe(false)
    childDirty.value = true
    expect(ctx.isDirty.value).toBe(true)
  })

  it('isDirty returns false after unregister', () => {
    const ctx = mountProvider()
    const childDirty = ref(true)
    ctx.register(childDirty, async () => {})
    expect(ctx.isDirty.value).toBe(true)
    ctx.unregister()
    expect(ctx.isDirty.value).toBe(false)
  })

  // Regression: the plain-`let childDirty` bug.
  // When isDirty is evaluated BEFORE register() is called, the computed
  // collects no reactive deps and caches `false` permanently. Later
  // registration of a child dirty ref never invalidates the cached value,
  // so isDirty stays false for the lifetime of the provider — breaking
  // the Save button and route-leave guard for every settings tab.
  it('isDirty tracks a child ref registered AFTER first read (late registration)', () => {
    const ctx = mountProvider()

    // Prime the computed cache while no child is registered (must be false).
    expect(ctx.isDirty.value).toBe(false)

    // Register a child ref that is initially clean, then dirty.
    const childDirty = ref(false)
    ctx.register(childDirty, async () => {})
    expect(ctx.isDirty.value).toBe(false)

    // This must return true — the plain-`let` version cached false and
    // never re-evaluated, so this assertion was the failure gate.
    childDirty.value = true
    expect(ctx.isDirty.value).toBe(true)
  })
})
