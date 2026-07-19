<script setup lang="ts">
/**
 * Space presentation settings — this space's CARD identity (its FACE): cover
 * image, card source (auto / og:card / video / animation), kicker label,
 * accent color, focal-point remix. The card STYLE is the container's choice,
 * rendered through the universal CardSpec partial — not a per-space setting.
 * Page layout (the landing-page sections) lives in the space's Portal tab —
 * one owner per concern.
 *
 * Lives in the space Settings tab next to the registry-driven SettingsSurface;
 * presentation is a cohesive group with pickers and conditional controls, so it
 * is a dedicated section rather than registry scalars. Saves through the narrow
 * space-admin endpoint (updateSpaceSettings) — these fields shape only this
 * space's own look, never infrastructure.
 */
import { ref, watch, onMounted, computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { getSpace, updateSpaceSettings, listRemixesForFile } from '@/api/client'
import type { SpaceInfo } from '@/api/types'
import { toErrorMessage } from '@/utils/error'
import SectionCard from '@/components/ui/SectionCard.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import MediaPickerModal from '@/components/MediaPickerModal.vue'
import ColorSeedInput from '@/components/ui/ColorSeedInput.vue'
import { useFormSnapshot } from '@/composables/useFormSnapshot'
import { useSettingsSave } from '@/composables/useSettingsSave'
import '../../../../engine/scaffold/themes/vanilla-base/static/card-animations.css'

const { t } = useI18n()

// Keep in sync with CARD_ANIMATIONS in engine/crates/sakka-content/src/content/space.rs
const cardAnimations = computed(() => [
  { id: 'drift', label: t('kanri.settings.presentationSection.animDrift') },
  { id: 'aurora', label: t('kanri.settings.presentationSection.animAurora') },
  { id: 'shimmer', label: t('kanri.settings.presentationSection.animShimmer') },
  { id: 'mesh', label: t('kanri.settings.presentationSection.animMesh') },
])

const props = defineProps<{ space: SpaceInfo }>()

const cover = ref('')
const cardSource = ref('')
const cardAnimation = ref('')
const coverRemixId = ref<number | null>(null)
const coverVideo = ref('')
const cardLabel = ref('')
const accentColor = ref('')

const coverRemixes = ref<{ id: number; label: string }[]>([])
const showCoverPicker = ref(false)
const showVideoPicker = ref(false)
const error = ref('')

// Projects the 7 editable fields from a SpaceInfo row onto the working copy.
// Shared by the prop-prefill and the fetch-derived result below so there is
// one place that knows the field mapping.
function applyFields(sp: SpaceInfo) {
  cover.value = sp.cover ?? ''
  cardSource.value = sp.card_source ?? ''
  cardAnimation.value = sp.card_animation ?? ''
  coverRemixId.value = sp.cover_remix_id ?? null
  coverVideo.value = sp.cover_video ?? ''
  cardLabel.value = sp.card_label ?? ''
  accentColor.value = sp.accent_color ?? ''
}

// Re-fetches the authoritative space row via getSpace() — the same call
// SettingsSurface.load() makes — rather than trusting props.space, which
// SpaceView fetches once and never refreshes after a save (see SpaceView.vue's
// :key comment). Used as the mount-time loader AND, passed to useSettingsSave
// below, as the discard function: Discard must undo edits back to the
// last-saved server state, not just whatever was on screen at mount time.
// props.space is applied first as a synchronous prefill (avoids a blank
// flash while the fetch is in flight) and then overwritten by the fetch
// result; takeSnapshot() only runs on that authoritative value, so the
// dirty-tracking baseline is never the stale prop alone.
async function load() {
  applyFields(props.space)
  error.value = ''
  try {
    const sp = await getSpace(props.space.slug)
    applyFields(sp)
    takeSnapshot()
  } catch (e) {
    error.value = toErrorMessage(e, t('kanri.settings.presentationSection.loadError'))
  }
}
onMounted(load)

watch(cover, async (file) => {
  if (!file) { coverRemixes.value = []; coverRemixId.value = null; return }
  try {
    const r = await listRemixesForFile(file)
    coverRemixes.value = r.map(rx => ({ id: rx.id, label: rx.label || t('kanri.settings.presentationSection.untitled') }))
  } catch { coverRemixes.value = [] }
}, { immediate: true })

// Dirty tracking over exactly the editable values save() reads below.
const { isDirty, takeSnapshot } = useFormSnapshot(() => [
  cover.value, cardSource.value, cardAnimation.value,
  coverRemixId.value, coverVideo.value, cardLabel.value, accentColor.value,
])

async function save() {
  error.value = ''
  try {
    // layout is deliberately absent: the Portal tab owns page layout, and
    // resending it here would clobber a preset cleared by a sections save.
    await updateSpaceSettings(props.space.slug, {
      cover: cover.value,
      card_source: cardSource.value,
      card_animation: cardSource.value === 'animation' ? cardAnimation.value : '',
      cover_remix_id: coverRemixId.value ?? 0,
      cover_video: cardSource.value === 'video' ? coverVideo.value : '',
      card_label: cardLabel.value,
      accent_color: accentColor.value,
    })
    takeSnapshot()
  } catch (e) {
    error.value = toErrorMessage(e, t('kanri.settings.presentationSection.saveError'))
    throw e
  }
}

useSettingsSave(isDirty, save, load)
</script>

<template>
  <div class="presentation" data-testid="kanri-presentation-section">
    <SectionCard>
      <h3 class="text-xs font-semibold text-admin-muted uppercase tracking-wider mb-3">{{ t('kanri.settings.presentationSection.heading') }}</h3>
      <div class="space-y-3">
        <div>
          <label class="text-xs text-admin-muted block mb-1">{{ t('kanri.settings.presentationSection.coverImage') }}</label>
          <div v-if="cover" class="space-y-2">
            <div class="rounded-md overflow-hidden border border-admin-border bg-admin-surface">
              <img :src="`/media/${cover}`" :alt="cover" class="w-full h-32 object-cover" />
            </div>
            <div class="flex items-center justify-between">
              <span class="text-xs text-admin-muted truncate">{{ cover }}</span>
              <button
                class="text-xs text-red-500 hover:text-red-700 bg-transparent border-none cursor-pointer p-0"
                @click="cover = ''"
              >{{ t('kanri.settings.presentationSection.remove') }}</button>
            </div>
          </div>
          <button
            class="w-full text-xs px-3 py-1.5 rounded-md border border-admin-border bg-admin-surface text-admin-fg hover:bg-admin-accent-soft cursor-pointer"
            @click="showCoverPicker = true"
          >
            {{ cover ? t('kanri.settings.presentationSection.changeCover') : t('kanri.settings.presentationSection.chooseCover') }}
          </button>
        </div>

        <div>
          <label class="text-xs text-admin-muted block mb-1">{{ t('kanri.settings.presentationSection.source') }}</label>
          <select
            v-model="cardSource"
            class="w-full text-sm px-2.5 py-1.5 rounded-md border border-admin-border bg-admin-surface"
            data-testid="presentation-card-source"
          >
            <option value="">{{ t('kanri.settings.presentationSection.sourceAuto') }}</option>
            <option value="og">{{ t('kanri.settings.presentationSection.sourceOg') }}</option>
            <option value="video">{{ t('kanri.settings.presentationSection.sourceVideo') }}</option>
            <option value="animation">{{ t('kanri.settings.presentationSection.sourceAnimation') }}</option>
          </select>
        </div>
        <div v-if="cardSource === 'animation'" class="fx-gallery" data-testid="presentation-animation-gallery">
          <button
            v-for="fx in cardAnimations" :key="fx.id" type="button"
            class="fx-tile feature-anim" :class="['fx-' + fx.id, { 'is-selected': cardAnimation === fx.id }]"
            :data-fx="fx.id"
            :aria-pressed="cardAnimation === fx.id"
            @click="cardAnimation = fx.id"
          ><span class="fx-tile-label">{{ fx.label }}</span></button>
        </div>
        <div v-if="cardSource === 'video'">
          <label class="text-xs text-admin-muted block mb-1">{{ t('kanri.settings.presentationSection.coverVideoLabel') }}</label>
          <div v-if="coverVideo" class="flex items-center justify-between mb-1.5">
            <span class="text-xs text-admin-muted truncate">{{ coverVideo }}</span>
            <button class="text-xs text-red-500 hover:text-red-700 bg-transparent border-none cursor-pointer p-0" @click="coverVideo = ''">{{ t('kanri.settings.presentationSection.remove') }}</button>
          </div>
          <button
            class="w-full text-xs px-3 py-1.5 rounded-md border border-admin-border bg-admin-surface text-admin-fg hover:bg-admin-accent-soft cursor-pointer"
            @click="showVideoPicker = true"
          >
            {{ coverVideo ? t('kanri.settings.presentationSection.changeVideo') : t('kanri.settings.presentationSection.chooseVideo') }}
          </button>
        </div>

        <div>
          <label class="text-xs text-admin-muted block mb-1">{{ t('kanri.settings.presentationSection.kickerLabel') }}</label>
          <input
            v-model="cardLabel"
            type="text"
            maxlength="40"
            :placeholder="t('kanri.settings.presentationSection.kickerPlaceholder')"
            class="w-full text-sm px-2.5 py-1.5 rounded-md border border-admin-border bg-admin-surface"
            data-testid="presentation-card-label"
          >
        </div>
        <div>
          <label class="text-xs text-admin-muted block mb-1">{{ t('kanri.settings.presentationSection.accentColor') }}</label>
          <ColorSeedInput v-model="accentColor" data-testid="presentation-accent" />
          <p class="text-[10px] text-admin-muted mt-1">{{ t('kanri.settings.presentationSection.accentHint') }}</p>
        </div>

        <div v-if="cover">
          <label class="text-xs text-admin-muted block mb-1">{{ t('kanri.settings.presentationSection.focalPoint') }}</label>
          <div class="flex items-center gap-2">
            <select
              v-model.number="coverRemixId"
              class="flex-1 text-sm px-2.5 py-1.5 rounded-md border border-admin-border bg-admin-surface"
            >
              <option :value="null">{{ t('kanri.settings.presentationSection.remixNone') }}</option>
              <option v-for="r in coverRemixes" :key="r.id" :value="r.id">{{ r.label }}</option>
            </select>
            <router-link
              :to="`/admin/media/remix/${encodeURIComponent(cover)}`"
              class="text-xs text-admin-accent hover:text-admin-accent whitespace-nowrap"
            >{{ t('kanri.settings.presentationSection.edit') }}</router-link>
          </div>
          <p v-if="coverRemixes.length === 0" class="text-xs text-admin-muted mt-1">
            {{ t('kanri.settings.presentationSection.noRemixes') }}
            <router-link
              :to="`/admin/media/remix/${encodeURIComponent(cover)}`"
              class="text-admin-accent hover:text-admin-accent"
            >{{ t('kanri.settings.presentationSection.createOne') }}</router-link>
          </p>
        </div>

        <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />
      </div>
    </SectionCard>

    <MediaPickerModal
      v-if="showCoverPicker"
      @select="(url: string) => { cover = url.split('/').pop()!; showCoverPicker = false }"
      @close="showCoverPicker = false"
    />
    <MediaPickerModal
      v-if="showVideoPicker"
      @select="(url: string) => { coverVideo = url.split('/').pop()!; showVideoPicker = false }"
      @close="showVideoPicker = false"
    />
  </div>
</template>

<style scoped>
.presentation { padding: 0 28px; max-width: 720px; }

.fx-gallery { display: grid; grid-template-columns: repeat(2, 1fr); gap: 0.6rem; margin-top: 0.6rem; --card-accent: #6c8cff; }
.fx-tile { position: relative; aspect-ratio: 16 / 9; border: 2px solid transparent; border-radius: 0.5rem; overflow: hidden; cursor: pointer; padding: 0; }
.fx-tile.is-selected { border-color: var(--card-accent, #6c8cff); }
.fx-tile-label { position: absolute; left: 0.5rem; bottom: 0.4rem; z-index: 2; font-size: 0.7rem; font-weight: 600; color: #fff; text-shadow: 0 1px 2px rgba(0,0,0,.6); }
</style>
