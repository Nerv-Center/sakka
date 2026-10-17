import { afterEach, describe, expect, it, vi } from 'vitest'
import { flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { EditorContent, type Editor } from '@tiptap/vue-3'
import en from '@/i18n/locales/en.json'
import RichTextModal from './RichTextModal.vue'
import RichTextField from './RichTextField.vue'
import { computed } from 'vue'
import { destinationOwner } from '@/components/navigation/destination-context'
import DestinationField from '@/components/navigation/DestinationField.vue'

const wrappers: ReturnType<typeof mount>[] = []
const global = () => ({ plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })], stubs: { Teleport: true } })
async function modal(value: string) {
  const wrapper = mount(RichTextModal, { props: { value }, global: global(), attachTo: document.body })
  wrappers.push(wrapper)
  await flushPromises()
  return wrapper
}
afterEach(() => { for (const wrapper of wrappers.splice(0)) wrapper.unmount() })

describe('formatted text draft dialog', () => {
  it('authors a portable link with its structured destination in the same Apply event', async () => {
    const wrapper = mount(RichTextModal, { props: { value: '<p>Characters</p>', links: {} }, global: { ...global(), provide: { [destinationOwner as symbol]: computed(() => 'news') }, stubs: { Teleport: true, DestinationField: true } } })
    wrappers.push(wrapper); await flushPromises()
    const editor = wrapper.findComponent(EditorContent).props('editor') as Editor
    editor.commands.setTextSelection({ from: 1, to: 11 })
    await wrapper.get('button[aria-label="Edit link"]').trigger('click')
    const link = { target: { kind: 'portal', scope: { kind: 'this_space' } } }
    wrapper.getComponent(DestinationField).vm.$emit('update:modelValue', link)
    await flushPromises()
    await wrapper.findAll('button').find(b => b.text() === 'Apply')!.trigger('click')
    const [html, links] = wrapper.emitted('apply')![0]! as [string, Record<string, unknown>]
    const id = Object.keys(links)[0]!
    expect(html).toContain(`href="#sakka-link-${id}"`)
    expect(links[id]).toEqual(link)
  })
  it('rejects pasted markers whose destination did not travel with the text', async () => {
    const wrapper = await modal('<p>Original</p>')
    const editor = wrapper.findComponent(EditorContent).props('editor') as Editor
    editor.view.pasteHTML('<p><a href="#sakka-link-missing">Copied</a></p>')
    await flushPromises()
    expect(wrapper.get('[role=alert]').text()).toContain('missing its destination')
    expect(editor.getText()).not.toContain('Copied')
  })
  it('focuses the editable content after its asynchronous mount', async () => {
    // Real Teleport matters: the test stub moves focused slot nodes on updates.
    const wrapper = mount(RichTextModal, { props: { value: '<p>Text</p>' }, global: { plugins: global().plugins }, attachTo: document.body })
    wrappers.push(wrapper)
    await flushPromises()
    await vi.waitFor(() => expect(document.activeElement).toBe(document.querySelector('[contenteditable=true]')))
  })
  it('applies unchanged content byte-for-byte, preserving existing markup', async () => {
    const original = '<p>First <b>bold</b>.</p>\n<p>Second.</p>'
    const wrapper = await modal(original)
    await wrapper.findAll('button').find(b => b.text() === 'Apply')!.trigger('click')
    expect(wrapper.emitted('apply')).toEqual([[original]])
  })
  it('cancels an edited buffer without emitting content', async () => {
    const wrapper = await modal('<p>Original</p>')
    const editor = wrapper.findComponent(EditorContent).props('editor') as Editor
    editor.commands.insertContent('Changed')
    await wrapper.findAll('button').find(b => b.text() === 'Cancel')!.trigger('click')
    expect(wrapper.emitted('apply')).toBeUndefined()
    expect(wrapper.emitted('close')).toHaveLength(1)
  })
  it('supports real editor history and table content through Apply', async () => {
    const original = '<h3>Requirements</h3><table><tbody><tr><th colspan="2">System</th></tr><tr><td>Windows</td><td>Linux</td></tr></tbody></table>'
    const wrapper = await modal(original)
    const editor = wrapper.findComponent(EditorContent).props('editor') as Editor
    editor.commands.insertContent('Update ')
    expect(editor.getText()).toContain('Update')
    editor.commands.undo()
    expect(editor.getText()).not.toContain('Update')
    editor.commands.setTextSelection(2)
    editor.commands.insertContent('New ')
    await wrapper.findAll('button').find(b => b.text() === 'Apply')!.trigger('click')
    const html = wrapper.emitted('apply')![0]![0] as string
    expect(html).toContain('<h3>')
    expect(html).toContain('colspan="2"')
    expect(html).toContain('Windows')
    expect(html).toContain('Linux')
  })
  it('rejects unsafe link entry without mutating the draft', async () => {
    const wrapper = await modal('<p>Read this</p>')
    await wrapper.get('button[aria-label="Edit link"]').trigger('click')
    await wrapper.get('.link-form input').setValue('javascript:alert(1)')
    await wrapper.get('form').trigger('submit')
    expect(wrapper.get('[role=alert]').text()).toBe('Enter a valid link URL.')
    expect(wrapper.findComponent(EditorContent).props('editor')!.getHTML()).toBe('<p>Read this</p>')
    expect(wrapper.emitted('apply')).toBeUndefined()
  })
  it('preserves unsupported legacy source and renders only an inert readout', () => {
    const source = '<div class="layout"><p onclick="alert(1)">Original</p><img src="https://bad.example/a"></div>'
    const wrapper = mount(RichTextField, { props: { modelValue: source }, global: global() })
    wrappers.push(wrapper)
    expect(wrapper.get('textarea').element.value).toBe(source)
    expect(wrapper.get('.edit-content').attributes('disabled')).toBeDefined()
    expect(wrapper.find('img').exists()).toBe(false)
    expect(wrapper.find('[onclick]').exists()).toBe(false)
    expect(wrapper.emitted('update:modelValue')).toBeUndefined()
  })
})
