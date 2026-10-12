import { describe, expect, it } from 'vitest'
import { config, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import EncodingRecipeFields from './EncodingRecipeFields.vue'
import { recipeForKind } from '@/encoding/recipe.test-fixtures'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import en from '@/i18n/locales/en.json'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', messages: { en } })]

const limits = {
  image_quality_min: 10,
  image_quality_max: 95,
  video_crf_min: 0,
  video_crf_max: 51,
  video_max_height: 8192,
  blender_max_frame: 10000,
  batch_max_files: 25,
}

describe('EncodingRecipeFields', () => {
  it('offers quality only for AVIF images', () => {
    const avif = mount(EncodingRecipeFields, { props: { modelValue: recipeForKind('avif'), limits } })
    expect(avif.find('[data-testid="encoding-quality"]').exists()).toBe(true)

    const jxl = mount(EncodingRecipeFields, { props: { modelValue: recipeForKind('jxl'), limits } })
    expect(jxl.find('[data-testid="encoding-quality"]').exists()).toBe(false)
    expect(jxl.text()).toContain('default options')
  })

  it('edits video CRF, height, and AV1 while retaining required encode flags', async () => {
    const wrapper = mount(EncodingRecipeFields, { props: { modelValue: recipeForKind('video'), limits } })
    expect(wrapper.find('input[type="number"][aria-label="Video CRF"]').exists()).toBe(true)
    await wrapper.get('[data-testid="encoding-av1"] [role="switch"]').trigger('click')
    const update = wrapper.emitted('update:modelValue')!.at(-1)![0] as ReturnType<typeof recipeForKind>
    expect(update.video).toEqual({ normalize: true, optimize: true, crf: 23, av1: true, max_height: 0 })
    expect(wrapper.text()).not.toContain('Normalize')
    expect(wrapper.text()).not.toContain('Optimize')
  })

  it('edits Blender frame and output format within catalog limits', async () => {
    const wrapper = mount(EncodingRecipeFields, { props: { modelValue: recipeForKind('blender'), limits } })
    wrapper.getComponent(SearchSelect).vm.$emit('update:modelValue', 'jpeg')
    await wrapper.vm.$nextTick()
    const update = wrapper.emitted('update:modelValue')!.at(-1)![0] as ReturnType<typeof recipeForKind>
    expect(update.blender).toEqual({ frame: 1, format: 'jpeg', engine: null })
  })
})
