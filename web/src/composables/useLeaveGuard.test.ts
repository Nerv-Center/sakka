import { afterEach, describe, expect, it, vi } from 'vitest'
import { defineComponent, h, ref } from 'vue'
import { flushPromises, mount } from '@vue/test-utils'

type Guard = () => boolean | Promise<boolean>
const navigation = vi.hoisted(() => ({ leave: undefined as Guard | undefined, update: undefined as Guard | undefined }))
vi.mock('vue-router', () => ({
  onBeforeRouteLeave: (guard: Guard) => { navigation.leave = guard },
  onBeforeRouteUpdate: (guard: Guard) => { navigation.update = guard },
}))

import { useLeaveGuard } from './useLeaveGuard'

function setup(saveResult = true) {
  const dirty = ref(false)
  const save = vi.fn(async () => saveResult)
  let guard!: ReturnType<typeof useLeaveGuard>
  const wrapper = mount(defineComponent({
    setup() {
      guard = useLeaveGuard({ isDirty: () => dirty.value, save })
      return () => h('div')
    },
  }))
  return { dirty, save, guard, wrapper }
}

function beforeUnload(): Event {
  const event = new Event('beforeunload', { cancelable: true })
  window.dispatchEvent(event)
  return event
}

describe('useLeaveGuard', () => {
  afterEach(() => { navigation.leave = undefined; navigation.update = undefined })

  it('leaves without asking when nothing changed', () => {
    const { guard, wrapper } = setup()
    expect(navigation.leave!()).toBe(true)
    expect(navigation.update!()).toBe(true)
    expect(guard.prompting.value).toBe(false)
    expect(beforeUnload().defaultPrevented).toBe(false)
    wrapper.unmount()
  })

  it('asks before leaving with unsaved changes, and Stay keeps the page', async () => {
    const { dirty, guard, save, wrapper } = setup()
    dirty.value = true
    const result = navigation.leave!()
    expect(guard.prompting.value).toBe(true)
    guard.finishLeave(false)
    expect(await result).toBe(false)
    expect(guard.prompting.value).toBe(false)
    expect(save).not.toHaveBeenCalled()
    wrapper.unmount()
  })

  it('leaves without saving on Discard', async () => {
    const { dirty, guard, save, wrapper } = setup()
    dirty.value = true
    const result = navigation.leave!()
    guard.finishLeave(true)
    expect(await result).toBe(true)
    expect(save).not.toHaveBeenCalled()
    wrapper.unmount()
  })

  it('leaves after a successful save', async () => {
    const { dirty, guard, save, wrapper } = setup(true)
    dirty.value = true
    const result = navigation.leave!()
    await guard.saveAndLeave()
    expect(save).toHaveBeenCalledOnce()
    expect(await result).toBe(true)
    wrapper.unmount()
  })

  it('stays when the save fails', async () => {
    const { dirty, guard, wrapper } = setup(false)
    dirty.value = true
    const result = navigation.leave!()
    await guard.saveAndLeave()
    expect(await result).toBe(false)
    expect(guard.prompting.value).toBe(false)
    wrapper.unmount()
  })

  it('answers the latest navigation when a second one comes while the prompt is open', async () => {
    const { dirty, guard, wrapper } = setup()
    dirty.value = true
    const first = navigation.leave!()
    const second = navigation.update!()
    expect(await first).toBe(false)
    guard.finishLeave(true)
    expect(await second).toBe(true)
    wrapper.unmount()
  })

  it('asks the browser before closing the tab with unsaved changes', () => {
    const { dirty, wrapper } = setup()
    dirty.value = true
    expect(beforeUnload().defaultPrevented).toBe(true)
    wrapper.unmount()
    expect(beforeUnload().defaultPrevented).toBe(false)
  })

  it('stays when the editor goes away during the prompt', async () => {
    const { dirty, wrapper } = setup()
    dirty.value = true
    const result = navigation.leave!()
    wrapper.unmount()
    await flushPromises()
    expect(await result).toBe(false)
  })
})
