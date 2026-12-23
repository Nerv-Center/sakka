<script setup lang="ts">
import { ref, watch } from 'vue'
import type { PageSection } from '@/api/page-editor'
import MediaPickerModal from '@/components/MediaPickerModal.vue'
import MediaImage from '@/components/ui/MediaImage.vue'
import { usePageEditorI18n } from '@/composables/usePageEditorI18n'

const props = defineProps<{ section: Extract<PageSection, { type: 'hero' }>; uploadSpace?: string }>()
const emit = defineEmits<{ update: [values: Record<string, unknown>] }>()
const { t } = usePageEditorI18n()
const mode = ref(props.section.background_video ? 'video' : 'image')
const picking = ref<'hero_image' | 'background_video' | 'video_poster' | null>(null)
watch(() => props.section.id, () => { mode.value = props.section.background_video ? 'video' : 'image' })
function changeMode(value: string) {
  mode.value = value
  if (value === 'image') emit('update', { background_video: '' })
}
function select(src: string) {
  if (picking.value) emit('update', { [picking.value]: src.replace(/^\/?media\//, '') })
  picking.value = null
}
</script>

<template>
  <div class="hero-background">
    <label>{{ t('background') }}<select :value="mode" @change="changeMode(($event.target as HTMLSelectElement).value)"><option value="image">{{ t('image') }}</option><option value="video">{{ t('video') }}</option></select></label>
    <template v-if="mode === 'video'">
      <div class="media">
        <span>{{ t('video') }}</span>
        <div class="video-still"><MediaImage v-if="section.video_poster" :src="section.video_poster" alt="" /><span v-else class="i-carbon-video" aria-hidden="true" /></div>
        <span class="filename">{{ section.background_video || t('noVideo') }}</span>
        <div class="actions"><button type="button" @click="picking = 'background_video'">{{ t('chooseVideo') }}</button><button v-if="section.background_video" type="button" @click="emit('update', { background_video: '' })">{{ t('remove') }}</button></div>
      </div>
      <div class="media"><span>{{ t('posterImage') }}</span><div class="actions"><button type="button" @click="picking = 'video_poster'">{{ t('chooseImage') }}</button><button v-if="section.video_poster" type="button" @click="emit('update', { video_poster: '' })">{{ t('remove') }}</button></div></div>
      <label class="check"><input type="checkbox" :checked="section.video_autoplay" @change="emit('update', { video_autoplay: ($event.target as HTMLInputElement).checked })">{{ t('autoplay') }}</label>
      <label class="check"><input type="checkbox" :checked="section.video_loop" @change="emit('update', { video_loop: ($event.target as HTMLInputElement).checked })">{{ t('loop') }}</label>
    </template>
    <div v-else class="media"><span>{{ t('image') }}</span><MediaImage v-if="section.hero_image" class="image-still" :src="section.hero_image" alt="" /><div class="actions"><button type="button" @click="picking = 'hero_image'">{{ t('chooseImage') }}</button><button v-if="section.hero_image" type="button" @click="emit('update', { hero_image: '' })">{{ t('removeImage') }}</button></div></div>
    <MediaPickerModal v-if="picking" :upload-space="uploadSpace" :extensions="picking === 'background_video' ? ['mp4','webm','ogv'] : picking === 'video_poster' ? ['png','jpg','jpeg','webp','avif','gif'] : undefined" :title="picking === 'background_video' ? t('video') : t('image')" @select="select" @close="picking = null" />
  </div>
</template>

<style scoped>
.hero-background { display: grid; gap: 15px; margin-bottom: 15px; font-size: 12px; }
label,.media { display: grid; gap: 6px; }select { min-width: 0; width: 100%; padding: 9px 10px; border: 1px solid var(--admin-border); border-radius: 5px; color: var(--admin-fg); background: var(--admin-bg); font-size: 14px; }
.actions { display: flex; flex-wrap: wrap; gap: 6px; }button { min-height: 36px; padding: 6px 9px; background: var(--admin-surface); border: 1px solid var(--admin-border); border-radius: 5px; color: var(--admin-fg); cursor: pointer; }
.video-still { display: grid; place-items: center; aspect-ratio: 16/9; background: var(--admin-bg); border: 1px solid var(--admin-border); border-radius: 5px; overflow: hidden; }.video-still img { width: 100%; height: 100%; object-fit: cover; }.video-still span { font-size: 32px; }.filename { overflow-wrap: anywhere; color: var(--admin-muted); }.image-still { width: 44px; height: 44px; object-fit: cover; }
.check { display: flex; align-items: center; gap: 8px; min-height: 32px; }input { accent-color: var(--admin-accent); }:is(button,input,select):focus-visible { outline: 2px solid var(--admin-accent); outline-offset: 2px; }@media(max-width:800px) { button,.check { min-height: 44px; }select { font-size: 16px; } }
</style>
