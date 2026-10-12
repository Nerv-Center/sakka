<script setup lang="ts">
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { listAdminSpaces } from '@/api/client'
import { usePageLoad } from '@/composables/usePageLoad'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import SpacePermissionPolicy from './SpacePermissionPolicy.vue'

const { t } = useI18n()
const spaces = ref<Awaited<ReturnType<typeof listAdminSpaces>>>([])
const selected = ref('')
const error = ref('')
const { loading } = usePageLoad(async () => {
  spaces.value = await listAdminSpaces()
  selected.value = spaces.value[0]?.slug ?? ''
}, error)
const options = computed(() => spaces.value.map(space => ({ name: space.name, slug: space.slug })))
</script>

<template>
  <div class="space-permissions-settings max-w-3xl" data-testid="space-permissions-settings">
    <p class="permissions-intro">{{ t('settings.spacePermissions.intro') }}</p>
    <LoadingPlaceholder v-if="loading" />
    <ErrorBanner v-if="error" role="alert" :message="error" :dismissible="false" />
    <template v-if="!loading && spaces.length">
      <div class="space-picker">
        <span class="space-picker-label" data-testid="policy-space-label">{{ t('settings.spacePermissions.space') }}</span>
        <SearchSelect id="policy-space" :aria-label="t('settings.spacePermissions.space')" v-model="selected" :options="options" :clearable="false" size="lg" full-width class="space-selector" />
      </div>
      <SpacePermissionPolicy v-if="selected" :key="selected" :space="selected" />
    </template>
    <p v-else-if="!loading && !error" class="text-admin-muted">{{ t('settings.spacePermissions.empty') }}</p>
  </div>
</template>

<style scoped>
.space-permissions-settings { min-width: 0; }
.permissions-intro { margin: 0 0 24px; max-width: 60ch; font-size: 0.8125rem; line-height: 1.6; color: var(--admin-muted); }
.space-picker { display: flex; flex-direction: column; align-items: flex-start; gap: 8px; margin-bottom: 24px; }
.space-picker-label { font-size: 0.8125rem; font-weight: 600; color: var(--admin-fg); }
.space-selector { max-width: 22rem; }
</style>
