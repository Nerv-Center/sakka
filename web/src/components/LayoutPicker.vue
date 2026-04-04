<script setup lang="ts">
/**
 * Legacy wrapper — delegates to PresetPicker with blog layout presets.
 * Used by SpaceEditorPage (will be removed when layout moves to theme workspace).
 */
import PresetPicker from '@/components/ui/PresetPicker.vue'
import { blogLayoutPresets } from '@/components/ui/wireframes'

const model = defineModel<string>({ required: true })
</script>

<template>
  <PresetPicker v-model="model" :presets="blogLayoutPresets" />
</template>
