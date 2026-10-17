import { describe, expect, it } from 'vitest'
import { mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import type { PageSection } from '@/api/page-editor'
import en from '@/i18n/locales/en.json'
import ChildSections from './ChildSections.vue'

const leaf = (id: string): PageSection => ({ id, name: id, type: 'text', title: '', body: '', style: '', reveal: 'none', band: { full_bleed: false, background_color: '', background_image: '', sticky: false, sticky_height: '' }, css: '', css_enabled: false, script: null, script_enabled: false })
const types = ['text', 'group', 'tabs'].map(name => ({ name, label: name, fields: [{ name: name === 'group' ? 'sections' : name === 'tabs' ? 'tabs' : 'body', label: name, field_type: name, default: name === 'text' ? '' : [] }] }))
const setup = (depth = 0, count = 3) => mount(ChildSections, { props: { sections: [leaf('Description'), leaf('Screenshots')], types, depth, sectionCount: count }, global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })] } })

describe('nested section controls', () => {
  it('selects children and reorders within their group', async () => {
    const wrapper = setup()
    await wrapper.findAll('.child-edit')[0]!.trigger('click')
    expect(wrapper.emitted('select')![0]).toEqual(['Description'])
    await wrapper.find('[aria-label="Move down: Description"]').trigger('click')
    expect((wrapper.emitted('update')![0]![0] as PageSection[]).map(s => s.id)).toEqual(['Screenshots', 'Description'])
    wrapper.unmount()
  })
  it('creates a child, selects it, and respects shared depth/count limits', async () => {
    const wrapper = setup()
    await wrapper.find('select').setValue('group')
    await wrapper.findAll('button').at(-1)!.trigger('click')
    const children = wrapper.emitted('update')![0]![0] as PageSection[]
    expect(children.at(-1)).toMatchObject({ type: 'group', sections: [] })
    expect(wrapper.emitted('select')![0]).toEqual([children.at(-1)!.id])
    await wrapper.setProps({ depth: 1 })
    expect(wrapper.findAll('option').map(o => o.attributes('value'))).toEqual(['', 'text'])
    await wrapper.find('select').setValue('text')
    await wrapper.setProps({ sectionCount: 64 })
    expect(wrapper.findAll('button').at(-1)!.attributes('disabled')).toBeDefined()
    wrapper.unmount()
  })
})
