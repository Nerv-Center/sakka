<script setup lang="ts">
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { listAdminSpaces } from '@/api/client'
import { usePageLoad } from '@/composables/usePageLoad'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import FormField from '@/components/ui/FormField.vue'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import SectionCard from '@/components/ui/SectionCard.vue'
import SpacePermissionPolicy from './SpacePermissionPolicy.vue'
import EmptyState from '@/components/ui/EmptyState.vue'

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
    <LoadingPlaceholder v-if="loading" />
    <ErrorBanner v-if="error" role="alert" :message="error" :dismissible="false" />
    <template v-if="!loading && spaces.length">
      <SectionCard class="space-picker" data-testid="space-picker-card">
        <FormField layout="row" :label="t('settings.spacePermissions.space')">
          <SearchSelect id="policy-space" :aria-label="t('settings.spacePermissions.space')" v-model="selected" :options="options" :clearable="false" size="lg" full-width />
        </FormField>
      </SectionCard>
      <SpacePermissionPolicy v-if="selected" :key="selected" :space="selected" />
    </template>
    <EmptyState v-else-if="!loading && !error" icon="i-carbon-unlocked">{{ t('settings.spacePermissions.empty') }}</EmptyState>
  </div>
</template>

<style scoped>
.space-permissions-settings { min-width: 0; }
.space-picker { margin-bottom: 20px; }
</style>
