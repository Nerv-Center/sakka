<script setup lang="ts">
import { ref } from 'vue'
import { getSettings, updateSettings, triggerBuild } from '@/api/client'
import { usePageLoad } from '@/composables/usePageLoad'
import { useFormSnapshot } from '@/composables/useFormSnapshot'
import { useSettingsSave } from '@/composables/useSettingsSave'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import FormField from '@/components/ui/FormField.vue'
import SectionCard from '@/components/ui/SectionCard.vue'

const customCss = ref('')
const customJs = ref('')
const allowCustomJs = ref(false)

const error = ref('')
const { isDirty, takeSnapshot } = useFormSnapshot(() => [
  customCss.value, customJs.value,
])

async function loadSettings() {
  const settings = await getSettings()
  customCss.value = settings.runtime_settings['site.custom_css'] ?? ''
  customJs.value = settings.runtime_settings['site.custom_js'] ?? ''
  allowCustomJs.value = settings.config.allow_custom_js
  takeSnapshot()
}

useSettingsSave(isDirty, saveSettings, loadSettings)

const { loading } = usePageLoad(loadSettings, error)

async function saveSettings() {
  await updateSettings({
    custom_css: customCss.value,
    custom_js: allowCustomJs.value ? customJs.value : undefined,
  })
  await triggerBuild()
  takeSnapshot()
}
</script>

<template>
  <LoadingPlaceholder v-if="loading" text="Loading custom code..." />

  <template v-else>
    <div class="max-w-xl">
      <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />

      <SectionCard title="Custom CSS">
        <FormField label="CSS Overrides" hint="Appended to every theme's stylesheet after build. Use to tweak colors, spacing, or any CSS without editing the theme.">
          <textarea
            v-model="customCss"
            rows="12"
            placeholder=":root { --accent: #e63946; }"
            class="input-base font-mono text-[13px] leading-relaxed resize-y"
            spellcheck="false"
          ></textarea>
        </FormField>
      </SectionCard>

      <SectionCard v-if="allowCustomJs" title="Custom JavaScript" class="mt-4">
        <div class="px-3 py-2 mb-3 rounded text-xs bg-amber-50 text-amber-700 border border-amber-200 leading-relaxed">
          <strong>Warning:</strong> Custom JavaScript runs on every page of your site. Only paste code you trust.
          Malicious scripts can steal data, deface your site, or compromise visitors.
          This feature is disabled on hosted instances.
        </div>
        <FormField label="Custom JS" hint="Injected as a &lt;script&gt; on every page after build. Runs after theme.js and components.js.">
          <textarea
            v-model="customJs"
            rows="12"
            placeholder="// Your custom JavaScript here"
            class="input-base font-mono text-[13px] leading-relaxed resize-y"
            spellcheck="false"
          ></textarea>
        </FormField>
      </SectionCard>
    </div>
  </template>
</template>
