import { describe, expect, it } from 'vitest'
import { defineComponent } from 'vue'
import { mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import { useRoleLabel } from './useRoleLabel'

function label(role: string): string {
  let result = ''
  mount(defineComponent({
    setup() {
      result = useRoleLabel()(role)
      return () => null
    },
  }), { global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })] } })
  return result
}

describe('useRoleLabel', () => {
  it('names every account and space role the same way', () => {
    expect(['admin', 'user', 'reader', 'author', 'editor', 'space-admin', 'instance-admin'].map(label))
      .toEqual(['Admin', 'User', 'Reader', 'Author', 'Editor', 'Space admin', 'Instance admin'])
  })

  it('prints a role it has no name for as the server sent it', () => {
    expect(label('owner')).toBe('owner')
  })
})
