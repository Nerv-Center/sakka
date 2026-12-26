<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { getSpaceScopedSettings, listRemixesForFile, patchSpaceSettings } from '@/api/client'
import type { SpaceInfo } from '@/api/types'
import { spaceScope } from '@/settings/scope'
import { toErrorMessage } from '@/utils/error'
import { isForbidden } from '@/api/http-error'
import SettingRow from '@/components/settings/SettingRow.vue'
import SectionCard from '@/components/ui/SectionCard.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import MediaPickerModal from '@/components/MediaPickerModal.vue'
import MediaImage from '@/components/ui/MediaImage.vue'
import { mediaFilename } from '@/utils/mediaPath'
import ColorSeedInput from '@/components/ui/ColorSeedInput.vue'
import '../../../../engine/scaffold/themes/vanilla-base/static/card-animations.css'

const props = withDefaults(defineProps<{ space: SpaceInfo; canCustomize?: boolean; canEditMedia?: boolean }>(), { canCustomize: false, canEditMedia: false })
const emit = defineEmits<{ 'permission-denied': [] }>()
function _handleFailure(cause: unknown) { if (isForbidden(cause)) emit('permission-denied') }
const { t } = useI18n()
const loading = ref(true)
const error = ref('')
const values = ref<Record<string, unknown>>({})
const cardSource = ref('')
const cover = ref('')
const cardLabelDraft = ref('')
/** The accent the input shows until a save succeeds, so a refused value stays
 *  in the field next to the server's message. */
const accentDraft = ref<string | null>(null)
const coverRemixes = ref<{ id: number; label: string }[]>([])
const showCoverPicker = ref(false)
const showVideoPicker = ref(false)
watch(() => props.canCustomize, (allowed) => { if (!allowed) { showCoverPicker.value = false; showVideoPicker.value = false } })
const scopeRef = computed(() => spaceScope(props.space.slug))
const cardAnimations = computed(() => [
  { id: 'drift', label: t('kanri.settings.presentationSection.animDrift') },
  { id: 'aurora', label: t('kanri.settings.presentationSection.animAurora') },
  { id: 'shimmer', label: t('kanri.settings.presentationSection.animShimmer') },
  { id: 'mesh', label: t('kanri.settings.presentationSection.animMesh') },
])

let loadVersion = 0
let remixLoadVersion = 0
async function load() {
  const version = ++loadVersion
  loading.value = true
  error.value = ''
  try {
    const scoped = await getSpaceScopedSettings(props.space.slug)
    if (version !== loadVersion) return
    const raw = (scoped.values ?? {}) as Record<string, unknown>
    values.value = {
      ...raw,
      cover: raw.cover ?? null,
      cover_remix_id: raw.cover_remix_id ?? null,
      cover_video: raw.cover_video ?? null,
      card_label: raw.card_label ?? null,
      accent_color: raw.accent_color ?? null,
      card_source: raw.card_source ?? null,
      card_animation: raw.card_animation ?? null,
    }
    cover.value = String(raw.cover ?? '')
    cardSource.value = String(raw.card_source ?? '')
    cardLabelDraft.value = String(raw.card_label ?? '')
    accentDraft.value = null
  } catch (cause) {
    if (version === loadVersion) error.value = toErrorMessage(cause, t('kanri.settings.presentationSection.loadError'))
  } finally {
    if (version === loadVersion) loading.value = false
  }
}
watch(() => props.space.slug, load, { immediate: true })

watch(cover, async (file) => {
  const version = ++remixLoadVersion
  if (!file) { coverRemixes.value = []; return }
  try {
    const remixes = await listRemixesForFile(file)
    if (version !== remixLoadVersion) return
    coverRemixes.value = remixes.map(remix => ({
      id: remix.id,
      label: remix.label || t('kanri.settings.presentationSection.untitled'),
    }))
  } catch {
    if (version === remixLoadVersion) coverRemixes.value = []
  }
}, { immediate: true })

async function commitCardLabel(next: unknown) {
  const value = String(next)
  await patchSpaceSettings(props.space.slug, { card_label: value === '' ? null : value })
}

async function commitCover(next: unknown) {
  await patchSpaceSettings(props.space.slug, {
    cover: next == null ? null : String(next),
    cover_remix_id: null,
  })
}

function coverCommitted(next: unknown) {
  cover.value = String(next ?? '')
  values.value = { ...values.value, cover_remix_id: null }
}
</script>

<template>
  <div class="presentation" data-testid="kanri-presentation-section">
    <LoadingPlaceholder v-if="loading" :text="t('kanri.settings.settingsSurface.loading')" />
    <template v-else>
      <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />
      <SectionCard :title="t('kanri.settings.presentationSection.heading')">
        <SettingRow :disabled="!canCustomize" @failed="_handleFailure" key-name="cover" :scope="scopeRef" :initial-value="values.cover" commit-mode="atomic" :commit-fn="commitCover" @committed="coverCommitted">
          <template #default="{ value, commit, disabled, controlAttrs }">
            <div class="media-control w-80 max-w-full" v-bind="controlAttrs">
              <div v-if="value" class="space-y-2 mb-2">
                <div class="rounded-md overflow-hidden border border-admin-border bg-admin-surface">
                  <MediaImage :src="String(value)" :alt="String(value)" class="w-full h-24 object-cover" />
                </div>
                <div class="flex items-center justify-between gap-2">
                  <span class="text-xs text-admin-muted truncate">{{ value }}</span>
                  <button type="button" class="link-danger" :disabled="disabled" :aria-describedby="controlAttrs['aria-describedby']" :aria-busy="controlAttrs['aria-busy']" :aria-invalid="controlAttrs['aria-invalid']" @click="commit(null)">{{ t('kanri.settings.presentationSection.remove') }}</button>
                </div>
              </div>
              <button type="button" class="picker-button" :disabled="disabled" data-action="choose-cover" :aria-describedby="controlAttrs['aria-describedby']" :aria-busy="controlAttrs['aria-busy']" :aria-invalid="controlAttrs['aria-invalid']" @click="showCoverPicker = true">
                {{ value ? t('kanri.settings.presentationSection.changeCover') : t('kanri.settings.presentationSection.chooseCover') }}
              </button>
              <MediaPickerModal v-if="showCoverPicker" :upload-space="space.slug" @select="(url: string) => { commit(mediaFilename(url)); showCoverPicker = false }" @close="showCoverPicker = false" />
            </div>
          </template>
        </SettingRow>

        <SettingRow :disabled="!canCustomize" @failed="_handleFailure" key-name="card_source" :scope="scopeRef" :initial-value="values.card_source" commit-mode="atomic" @committed="cardSource = String($event ?? '')">
          <template #default="{ value, commit, disabled, controlAttrs }">
            <select :value="String(value ?? '')" :disabled="disabled" class="input-select w-80 max-w-full" data-testid="presentation-card-source" v-bind="controlAttrs" @change="commit(($event.target as HTMLSelectElement).value || null)">
              <option value="">{{ t('kanri.settings.presentationSection.sourceAuto') }}</option>
              <option value="og">{{ t('kanri.settings.presentationSection.sourceOg') }}</option>
              <option value="video">{{ t('kanri.settings.presentationSection.sourceVideo') }}</option>
              <option value="animation">{{ t('kanri.settings.presentationSection.sourceAnimation') }}</option>
            </select>
          </template>
        </SettingRow>

        <SettingRow @failed="_handleFailure" key-name="card_animation" :scope="scopeRef" :initial-value="values.card_animation" commit-mode="atomic" :disabled="!canCustomize || cardSource !== 'animation'" :disabled-reason="cardSource !== 'animation' ? t('settings.fields.card_animation.needsAnimation') : undefined">
          <template #default="{ value, commit, disabled, controlAttrs }">
            <div class="fx-gallery w-80 max-w-full" v-bind="controlAttrs">
              <button v-for="fx in cardAnimations" :key="fx.id" type="button" class="fx-tile feature-anim" :class="['fx-' + fx.id, { 'is-selected': value === fx.id }]" :data-fx="fx.id" :aria-pressed="value === fx.id" :aria-describedby="controlAttrs['aria-describedby']" :aria-busy="controlAttrs['aria-busy']" :aria-invalid="controlAttrs['aria-invalid']" :disabled="disabled" @click="commit(fx.id)"><span class="fx-tile-label">{{ fx.label }}</span></button>
            </div>
          </template>
        </SettingRow>

        <SettingRow @failed="_handleFailure" key-name="cover_video" :scope="scopeRef" :initial-value="values.cover_video" commit-mode="atomic" :disabled="!canCustomize || cardSource !== 'video'" :disabled-reason="cardSource !== 'video' ? t('settings.fields.cover_video.needsVideo') : undefined">
          <template #default="{ value, commit, disabled, controlAttrs }">
            <div class="media-control w-80 max-w-full" v-bind="controlAttrs">
              <div v-if="value" class="flex items-center justify-between gap-2 mb-2">
                <span class="text-xs text-admin-muted truncate">{{ value }}</span>
                <button type="button" class="link-danger" :disabled="disabled" :aria-describedby="controlAttrs['aria-describedby']" :aria-busy="controlAttrs['aria-busy']" :aria-invalid="controlAttrs['aria-invalid']" @click="commit(null)">{{ t('kanri.settings.presentationSection.remove') }}</button>
              </div>
              <button type="button" class="picker-button" :disabled="disabled" data-action="choose-video" :aria-describedby="controlAttrs['aria-describedby']" :aria-busy="controlAttrs['aria-busy']" :aria-invalid="controlAttrs['aria-invalid']" @click="showVideoPicker = true">
                {{ value ? t('kanri.settings.presentationSection.changeVideo') : t('kanri.settings.presentationSection.chooseVideo') }}
              </button>
              <MediaPickerModal v-if="showVideoPicker" :upload-space="space.slug" @select="(url: string) => { commit(mediaFilename(url)); showVideoPicker = false }" @close="showVideoPicker = false" />
            </div>
          </template>
        </SettingRow>

        <SettingRow :disabled="!canCustomize" @failed="_handleFailure" key-name="card_label" :scope="scopeRef" :initial-value="values.card_label" :commit-fn="commitCardLabel" @committed="cardLabelDraft = String($event ?? '')">
          <template #default="{ commit, disabled, controlAttrs }">
            <input v-model="cardLabelDraft" type="text" maxlength="40" :placeholder="t('kanri.settings.presentationSection.kickerPlaceholder')" :disabled="disabled" class="input-base w-80 max-w-full" v-bind="controlAttrs" @change="commit(cardLabelDraft)" @keydown.enter.prevent="commit(cardLabelDraft)" />
          </template>
        </SettingRow>

        <SettingRow :disabled="!canCustomize" @failed="_handleFailure" key-name="accent_color" :scope="scopeRef" :initial-value="values.accent_color" commit-mode="atomic" @committed="accentDraft = null">
          <template #default="{ value, commit, disabled, controlAttrs }">
            <div class="flex items-center gap-2" :class="disabled ? 'opacity-60' : ''">
              <ColorSeedInput :model-value="accentDraft ?? String(value ?? '')" emit-invalid :disabled="disabled" v-bind="controlAttrs" @update:model-value="accentDraft = $event" @change="accentDraft = $event; commit($event)" />
              <button v-if="value" type="button" class="link-danger" :disabled="disabled" :aria-describedby="controlAttrs['aria-describedby']" :aria-busy="controlAttrs['aria-busy']" :aria-invalid="controlAttrs['aria-invalid']" @click="commit(null)">{{ t('kanri.settings.presentationSection.remove') }}</button>
            </div>
          </template>
        </SettingRow>

        <SettingRow @failed="_handleFailure" :key="`cover-remix-${cover}`" key-name="cover_remix_id" :scope="scopeRef" :initial-value="values.cover_remix_id" commit-mode="atomic" :disabled="!canCustomize || !cover">
          <template #default="{ value, commit, disabled, controlAttrs }">
            <div class="w-80 max-w-full">
              <div class="flex items-center gap-2">
                <select :value="value == null ? '' : String(value)" :disabled="disabled" class="input-select flex-1" v-bind="controlAttrs" @change="commit(($event.target as HTMLSelectElement).value ? Number(($event.target as HTMLSelectElement).value) : null)">
                  <option value="">{{ t('kanri.settings.presentationSection.remixNone') }}</option>
                  <option v-for="remix in coverRemixes" :key="remix.id" :value="remix.id">{{ remix.label }}</option>
                </select>
                <router-link v-if="cover && canCustomize && canEditMedia" :to="`/admin/media/remix/${encodeURIComponent(cover)}`" class="text-xs text-admin-accent whitespace-nowrap">{{ t('kanri.settings.presentationSection.edit') }}</router-link>
              </div>
              <p v-if="cover && coverRemixes.length === 0" class="text-xs text-admin-muted mt-1">
                {{ t('kanri.settings.presentationSection.noRemixes') }}
                <router-link v-if="canCustomize && canEditMedia" :to="`/admin/media/remix/${encodeURIComponent(cover)}`" class="text-admin-accent">{{ t('kanri.settings.presentationSection.createOne') }}</router-link>
              </p>
            </div>
          </template>
        </SettingRow>
      </SectionCard>
    </template>
  </div>
</template>

<style scoped>
.presentation { max-width: 768px; }
.picker-button { width: 100%; font-size: 12px; padding: 6px 12px; border-radius: 6px; border: 1px solid var(--admin-border); background: var(--admin-surface); color: var(--admin-fg); cursor: pointer; }
.picker-button:disabled, .fx-tile:disabled { cursor: not-allowed; opacity: .55; }
.link-danger { font-size: 12px; color: var(--admin-danger-text); background: transparent; border: 0; padding: 0; cursor: pointer; }
.input-select { font-size: 14px; padding: 6px 10px; border-radius: 6px; border: 1px solid var(--admin-border); background: var(--admin-surface); color: var(--admin-fg); }
.fx-gallery { display: grid; grid-template-columns: repeat(2, 1fr); gap: .6rem; --card-accent: #6c8cff; }
.fx-tile { position: relative; aspect-ratio: 16 / 9; border: 2px solid transparent; border-radius: .5rem; overflow: hidden; cursor: pointer; padding: 0; }
.fx-tile.is-selected { border-color: var(--card-accent, #6c8cff); }
.fx-tile-label { position: absolute; left: .5rem; bottom: .4rem; z-index: 2; font-size: .7rem; font-weight: 600; color: #fff; text-shadow: 0 1px 2px rgba(0,0,0,.6); }
</style>
