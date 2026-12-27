<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { getSettings, getSpaceScopedSettings, patchSpaceSettings } from '@/api/client'
import type { SpaceInfo } from '@/api/types'
import { spaceScope } from '@/settings/scope'
import SettingRow from '@/components/settings/SettingRow.vue'
import SectionCard from '@/components/ui/SectionCard.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import LicensePicker from '@/components/ui/LicensePicker.vue'
import type { ConfirmRequest } from '@/composables/useSettingCommit'
import { useSpaceMadePublic } from '@/composables/useSpaceMadePublic'
import { toErrorMessage } from '@/utils/error'
import { isForbidden } from '@/api/http-error'

const props = withDefaults(defineProps<{ scope: SpaceInfo; area: 'settings' | 'customize'; canCustomize?: boolean }>(), { canCustomize: false })
const emit = defineEmits<{ 'permission-denied': [] }>()
function _handleFailure(cause: unknown) { if (isForbidden(cause)) emit('permission-denied') }
const { t, locale } = useI18n()
const spaceMadePublic = useSpaceMadePublic()
const loading = ref(true)
const error = ref('')
const values = ref<Record<string, unknown>>({})
const instanceValues = ref<Record<string, unknown>>({})
const themes = ref<string[]>([])
const scopeRef = computed(() => spaceScope(props.scope.slug))
// The published site renders with the built-in theme when the instance stores
// no default theme (or the legacy value "default").
const BUILTIN_THEME = 'vanilla-base'
function effectiveDefaultTheme(stored: string | null | undefined): string {
  return stored && stored !== 'default' ? stored : BUILTIN_THEME
}
// The select shows the inherited or stored theme, so both are always options,
// even a theme that is no longer installed.
const themeOptions = computed(() => {
  const slugs = new Set(themes.value)
  for (const slug of [instanceValues.value['site.default_theme'], values.value.theme]) {
    if (typeof slug === 'string' && slug) slugs.add(slug)
  }
  return [...slugs].map(slug => ({ name: slug, slug }))
})

let loadVersion = 0
async function load() {
  const version = ++loadVersion
  loading.value = true
  error.value = ''
  try {
    const [scoped, settings] = await Promise.all([getSpaceScopedSettings(props.scope.slug), getSettings()])
    if (version !== loadVersion) return
    const raw = (scoped.values ?? {}) as Record<string, unknown>
    values.value = {
      ...raw,
      name: raw.name ?? props.scope.name,
      description: raw.description ?? null,
      visibility: raw.visibility ?? props.scope.visibility,
      theme: raw.theme ?? null,
      default_visibility: raw.default_visibility ?? null,
      default_license: raw.default_license ?? null,
    }
    instanceValues.value = {
      'site.default_theme': effectiveDefaultTheme(settings.config.default_theme),
      'site.default_visibility': settings.config.default_visibility ?? 'public',
      'site.default_license': settings.config.default_license ?? '',
    }
    themes.value = settings.themes
  } catch (cause) {
    if (version === loadVersion) error.value = toErrorMessage(cause, t('kanri.settings.settingsSurface.loadError'))
  } finally {
    if (version === loadVersion) loading.value = false
  }
}

watch(() => props.scope.slug, load, { immediate: true })

/** Making a space private asks first when it uses S3 or has files there, and
 *  making a private space public or unlisted when it has private files. The
 *  answer is read when the option is picked, not taken from the page's load. */
function confirmVisibility(next: unknown) {
  return next === 'private' ? readPrivateQuestion() : spaceMadePublic.question(props.scope.slug, String(next))
}

/** Says how many files stayed private when the space was made public with them. */
const filesLeft = ref('')

async function commitVisibility(next: unknown, makeFilesPublic: boolean) {
  filesLeft.value = ''
  const { slug } = props.scope
  const saved = await (makeFilesPublic
    ? patchSpaceSettings(slug, { visibility: next }, { makeFilesPublic })
    : patchSpaceSettings(slug, { visibility: next }))
  filesLeft.value = spaceMadePublic.filesLeft(saved.private_files)
}

async function readPrivateQuestion(): Promise<ConfirmRequest | null> {
  const change = (await getSpaceScopedSettings(props.scope.slug)).private_change
  if (!change) throw new Error(t('kanri.settings.settingsSurface.loadError'))
  if (!change.leaves_s3 && !change.s3_files) return null
  const details: string[] = []
  if (change.leaves_s3) {
    details.push(change.private_uploads_refused
      ? t('kanri.settings.settingsSurface.makePrivate.uploadsRefused')
      : t('kanri.settings.settingsSurface.makePrivate.newFilesLocal'))
  }
  if (change.s3_files) {
    const count = new Intl.NumberFormat(locale.value).format(change.s3_files)
    details.push(t('kanri.settings.settingsSurface.makePrivate.s3Files', { count }, change.s3_files))
  }
  return {
    title: t('kanri.settings.settingsSurface.makePrivate.title'),
    details,
    confirmLabel: t('kanri.settings.settingsSurface.makePrivate.confirm'),
    variant: 'primary',
  }
}

async function commitDescription(next: unknown) {
  const value = String(next)
  await patchSpaceSettings(props.scope.slug, { description: value === '' ? null : value })
}
</script>

<template>
  <div class="max-w-3xl">
    <LoadingPlaceholder v-if="loading" :text="t('kanri.settings.settingsSurface.loading')" />
    <template v-else>
      <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />
      <SectionCard v-if="area === 'customize'" :title="t('kanri.settings.settingsSurface.cards.identity')" class="ss-section">
        <SettingRow :disabled="!canCustomize" @failed="_handleFailure" key-name="name" :scope="scopeRef" :initial-value="values.name" />
        <SettingRow :disabled="!canCustomize" @failed="_handleFailure" key-name="description" :scope="scopeRef" :initial-value="values.description" :commit-fn="commitDescription" multiline />
      </SectionCard>
      <SectionCard v-if="area === 'customize'" :title="t('kanri.settings.settingsSurface.cards.appearance')" class="ss-section">
        <SettingRow :disabled="!canCustomize" @failed="_handleFailure" key-name="theme" :scope="scopeRef" :initial-value="values.theme" inherits-from="site.default_theme" :instance-default="instanceValues['site.default_theme']" commit-mode="atomic">
          <template #default="{ value, commit, disabled, controlAttrs }">
            <SearchSelect :model-value="String(value ?? '')" :options="themeOptions" :disabled="disabled" :clearable="false" size="sm" class="w-80 max-w-full" v-bind="controlAttrs" @update:model-value="commit($event as string)" />
          </template>
        </SettingRow>
      </SectionCard>
      <SectionCard v-if="area === 'settings'" :title="t('kanri.settings.settingsSurface.cards.access')" class="ss-section">
        <ErrorBanner v-if="filesLeft" tone="warning" :message="filesLeft" @dismiss="filesLeft = ''" />
        <SettingRow key-name="visibility" :scope="scopeRef" :initial-value="values.visibility" commit-mode="atomic" :confirm-when="confirmVisibility" :commit-fn="commitVisibility" />
      </SectionCard>
      <SectionCard v-if="area === 'settings'" :title="t('kanri.settings.settingsSurface.cards.publishing')" class="ss-section">
        <SettingRow key-name="default_visibility" :scope="scopeRef" :initial-value="values.default_visibility" inherits-from="site.default_visibility" :instance-default="instanceValues['site.default_visibility']" commit-mode="atomic" />
        <SettingRow key-name="default_license" :scope="scopeRef" :initial-value="values.default_license" inherits-from="site.default_license" :instance-default="instanceValues['site.default_license']" commit-mode="atomic">
          <template #default="{ value, commit, disabled, controlAttrs }">
            <div :class="disabled ? 'opacity-60' : ''">
              <LicensePicker :model-value="String(value ?? '')" size="small" :disabled="disabled" v-bind="controlAttrs" @update:model-value="commit($event)" />
            </div>
          </template>
        </SettingRow>
      </SectionCard>
    </template>
  </div>
</template>

<style scoped>
.ss-section { margin-bottom: 18px; }
</style>
