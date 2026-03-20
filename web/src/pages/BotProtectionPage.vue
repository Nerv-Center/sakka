<script setup lang="ts">
import PageHeader from '@/components/ui/PageHeader.vue'
import BotProtectionSettings from './settings/BotProtectionSettings.vue'
import { provideSettingsSave } from '@/composables/useSettingsSave'

const { isDirty, saving, saveStatus, save, discard } = provideSettingsSave()
</script>

<template>
  <PageHeader title="Bot Protection" subtitle="Control how search engines and AI scrapers interact with your site." />

  <div class="flex-1 overflow-y-auto">
    <div class="p-8" :class="isDirty ? 'pb-24' : ''">
      <BotProtectionSettings />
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
          class="text-xs text-gray-400 hover:text-gray-600 bg-transparent border-none cursor-pointer"
          @click="discard()"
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
