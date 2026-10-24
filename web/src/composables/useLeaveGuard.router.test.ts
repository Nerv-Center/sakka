import { describe, expect, it } from 'vitest'
import { defineComponent, h, ref } from 'vue'
import { flushPromises, mount } from '@vue/test-utils'
import { createMemoryHistory, createRouter, RouterView } from 'vue-router'
import { useLeaveGuard } from './useLeaveGuard'

// With a real router: a second navigation while the prompt is open replaces
// the first, which vue-router cancels, so the prompt must answer the latest.
async function setup() {
  const dirty = ref(true)
  let guard!: ReturnType<typeof useLeaveGuard>
  const Editor = defineComponent({
    setup() {
      guard = useLeaveGuard({ isDirty: () => dirty.value, save: async () => true })
      return () => h('div', 'editor')
    },
  })
  const Other = defineComponent({ render: () => h('div', 'other') })
  const router = createRouter({
    history: createMemoryHistory(),
    routes: [
      { path: '/edit', component: Editor },
      { path: '/list', component: Other },
      { path: '/back', component: Other },
    ],
  })
  await router.push('/edit')
  const wrapper = mount(defineComponent({ render: () => h(RouterView) }), { global: { plugins: [router] } })
  await router.isReady()
  await flushPromises()
  return { router, guard: () => guard, wrapper }
}

describe('useLeaveGuard with a router', () => {
  it('Discard after a second navigation goes to the latest one', async () => {
    const { router, guard, wrapper } = await setup()

    void router.push('/list')
    await flushPromises()
    expect(guard().prompting.value).toBe(true)
    const latest = router.push('/back')
    await flushPromises()
    expect(guard().prompting.value).toBe(true)

    guard().finishLeave(true)
    await latest
    expect(router.currentRoute.value.path).toBe('/back')
    wrapper.unmount()
  })

  it('Stay after a second navigation keeps the editor', async () => {
    const { router, guard, wrapper } = await setup()

    void router.push('/list')
    await flushPromises()
    const latest = router.push('/back')
    await flushPromises()

    guard().finishLeave(false)
    await latest
    expect(router.currentRoute.value.path).toBe('/edit')
    expect(guard().prompting.value).toBe(false)
    wrapper.unmount()
  })
})
