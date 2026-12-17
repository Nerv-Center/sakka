import { mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { expect, it, vi } from 'vitest'
import en from '@/i18n/locales/en.json'
import HeroBackground from './HeroBackground.vue'
import MediaPickerModal from '@/components/MediaPickerModal.vue'
import { listMedia } from '@/api/media'
import MediaBrowser from '@/components/editor/MediaBrowser.vue'

vi.mock('@/api/media', () => ({ listMedia: vi.fn().mockResolvedValue([]), uploadMedia: vi.fn() }))
const global = { plugins: [createI18n({legacy:false,locale:'en',messages:{en}})] }
const section = {id:'hero',name:'Hero',type:'hero' as const,style:'',reveal:'none' as const,band:{full_bleed:false,background_color:'',background_image:'',sticky:false,sticky_height:''},title:'',subtitle:'',cta_text:'',cta_url:'',hero_style:'stack' as const,hero_image:'art.png',background_video:'hero.webm',video_poster:'poster.webp',video_autoplay:true,video_loop:true,layers:[],buttons:[],css:'',css_enabled:false,script:null,script_enabled:false}
it('edits the local video without autoplaying media in admin and preserves the image', async () => {
  const wrapper = mount(HeroBackground,{props:{section},global:{...global,stubs:{MediaPickerModal:true}}})
  try {
    expect(wrapper.find('video').exists()).toBe(false)
    await wrapper.findAll('button').find(b=>b.text()==='Choose video')!.trigger('click')
    const picker=wrapper.findComponent(MediaPickerModal)
    expect(picker.props('extensions')).toEqual(['mp4','webm','ogv'])
    picker.vm.$emit('select','/media/new.webm')
    expect(wrapper.emitted('update')!.at(-1)).toEqual([{background_video:'new.webm'}])
    await wrapper.get('select').setValue('image')
    expect(wrapper.emitted('update')!.at(-1)).toEqual([{background_video:''}])
    expect(wrapper.get('img').attributes('src')).toBe('/media/art.png')
  } finally { wrapper.unmount() }
})
it('filters the shared picker and rejects incompatible upload selections', async () => {
  vi.mocked(listMedia).mockResolvedValue([{name:'clip.webm',url:'/media/clip.webm',size:12},{name:'picture.png',url:'/media/picture.png',size:12}])
  const wrapper=mount(MediaPickerModal,{props:{extensions:['mp4','webm'],title:'Video'},global:{...global,stubs:{BaseModal:{template:'<div><slot /></div>'},MediaBrowser:true}}})
  try {
    await vi.waitFor(()=>expect(wrapper.findComponent(MediaBrowser).props('mediaItems')).toHaveLength(1))
    const browser=wrapper.findComponent(MediaBrowser)
    browser.vm.$emit('select','/media/picture.png',null)
    expect(wrapper.emitted('select')).toBeUndefined()
    browser.vm.$emit('select','/media/clip.webm',null)
    expect(wrapper.emitted('select')).toEqual([['/media/clip.webm',null]])
  } finally {wrapper.unmount()}
})
