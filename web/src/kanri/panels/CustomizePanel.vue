<script setup lang="ts">
import { ref } from 'vue'
import { useSettingAnchor } from '@/settings/useSettingAnchor'
const root = ref<HTMLElement | null>(null)
useSettingAnchor(root)
import type { SpaceInfo } from '@/api/types'
import SettingsSurface from '@/kanri/settings/SettingsSurface.vue'
import PresentationSection from '@/kanri/settings/PresentationSection.vue'
import CustomizationNotice from '@/kanri/settings/CustomizationNotice.vue'
import PageHeader from '@/components/ui/PageHeader.vue'
import { useI18n } from 'vue-i18n'

defineProps<{ space: SpaceInfo; canCustomize: boolean; canEditMedia: boolean }>()
const emit = defineEmits<{ 'permission-denied': [] }>()
const { t } = useI18n()
</script>

<template>
  <div ref="root">
    <PageHeader :title="t('kanri.shell.nav.views.identityAppearance')" />
    <div class="p-4 md:p-8">
      <CustomizationNotice v-if="!canCustomize" />
      <SettingsSurface :scope="space" area="customize" :can-customize="canCustomize" @permission-denied="emit('permission-denied')" />
      <PresentationSection :space="space" :can-edit-media="canEditMedia" :can-customize="canCustomize" @permission-denied="emit('permission-denied')" />
    </div>
  </div>
</template>
