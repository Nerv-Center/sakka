<script setup lang="ts">
import { useRoute } from 'vue-router'
import { settingsSections } from './settings/sections'
import PageHeader from '../components/ui/PageHeader.vue'
import { provideSettingsSave } from '../composables/useSettingsSave'

const route = useRoute()
const { isDirty, saving, saveStatus, save } = provideSettingsSave()

function isActive(sectionId: string): boolean {
  return route.path.endsWith(`/${sectionId}`)
}
</script>

<template>
  <PageHeader title="Settings" />

  <div class="flex-1 overflow-y-auto">
    <!-- Tabs -->
    <div class="px-8 border-b border-gray-200 bg-white flex gap-0">
      <RouterLink
        v-for="section in settingsSections"
        :key="section.id"
        :to="`/settings/${section.id}`"
        class="px-4 py-2.5 text-sm border-b-2 -mb-px transition-colors no-underline"
        :class="isActive(section.id)
          ? 'border-indigo-500 text-indigo-600 font-medium'
          : 'border-transparent text-gray-500 hover:text-gray-700 hover:border-gray-300'"
      >
        <div v-if="section.icon" :class="section.icon" class="inline-block mr-1.5 text-base align-text-bottom op-70" />
        {{ section.label }}
      </RouterLink>
    </div>

    <!-- Active section -->
    <div class="p-8" :class="isDirty ? 'pb-24' : ''">
      <RouterView />
    </div>
  </div>

  <!-- Sticky save footer -->
  <Transition name="save-footer">
    <div
      v-if="isDirty || saving || saveStatus === 'saved'"
      class="fixed bottom-0 left-0 right-0 bg-white border-t border-gray-200 px-8 py-3 flex items-center gap-3 z-50"
      style="box-shadow: 0 -2px 8px rgba(0,0,0,0.04)"
    >
      <div
        class="w-1.5 h-1.5 rounded-full shrink-0"
        :class="saveStatus === 'saved' ? 'bg-emerald-500' : 'bg-orange-400'"
      />
      <span class="text-xs" :class="saveStatus === 'saved' ? 'text-emerald-600' : 'text-gray-500'">
        {{ saveStatus === 'saved' ? 'Saved' : 'Unsaved changes' }}
      </span>
      <span v-if="saveStatus === 'error'" class="text-xs text-red-500 ml-1">Save failed</span>
      <div class="ml-auto flex items-center gap-3">
        <button
          class="text-xs text-gray-400 hover:text-gray-600 bg-transparent border-none cursor-pointer underline"
          @click="$router.go(0)"
        >Discard</button>
        <button
          class="btn-primary"
          :disabled="saving || !isDirty"
          @click="save()"
        >{{ saving ? 'Saving...' : 'Save' }}</button>
      </div>
    </div>
  </Transition>
</template>

<style scoped>
.save-footer-enter-active,
.save-footer-leave-active {
  transition: transform 0.2s ease, opacity 0.2s ease;
}
.save-footer-enter-from,
.save-footer-leave-to {
  transform: translateY(100%);
  opacity: 0;
}
</style>
