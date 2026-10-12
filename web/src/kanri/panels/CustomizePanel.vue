<script setup lang="ts">
import { ref } from 'vue'
import { useSettingAnchor } from '@/settings/useSettingAnchor'
const root = ref<HTMLElement | null>(null)
useSettingAnchor(root)
import type { SpaceInfo } from '@/api/types'
import SettingsSurface from '@/kanri/settings/SettingsSurface.vue'
import PresentationSection from '@/kanri/settings/PresentationSection.vue'
import CustomizationNotice from '@/kanri/settings/CustomizationNotice.vue'

defineProps<{ space: SpaceInfo; canCustomize: boolean; canEditMedia: boolean }>()
const emit = defineEmits<{ 'permission-denied': [] }>()
</script>

<template>
  <div ref="root" class="pb-7">
    <CustomizationNotice v-if="!canCustomize" />
    <SettingsSurface :scope="space" area="customize" :can-customize="canCustomize" @permission-denied="emit('permission-denied')" />
    <PresentationSection :space="space" :can-edit-media="canEditMedia" :can-customize="canCustomize" @permission-denied="emit('permission-denied')" />
  </div>
</template>
