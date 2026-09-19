import { describe, it, expect } from 'vitest'
import { shallowMount } from '@vue/test-utils'
import BotProtectionSection from './BotProtectionSection.vue'
import BotProtectionSettings from './BotProtectionSettings.vue'

describe('BotProtectionSection', () => {
  it('mounts the policy settings at the hub route', () => {
    expect(shallowMount(BotProtectionSection).findComponent(BotProtectionSettings).exists()).toBe(true)
  })
})
