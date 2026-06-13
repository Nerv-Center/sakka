<script setup lang="ts">
/**
 * Space presentation settings — this space's CARD identity: cover image,
 * card display style (incl. the Custom composition: Background / Title /
 * Description axes), cover video, focal-point remix. Page layout (the
 * landing-page sections) lives in the space's Portal tab — one owner per
 * concern.
 *
 * Lives in the space Settings tab next to the registry-driven SettingsSurface;
 * presentation is a cohesive group with pickers and conditional controls, so it
 * is a dedicated section rather than registry scalars. Saves through the narrow
 * space-admin endpoint (updateSpaceSettings) — these fields shape only this
 * space's own look, never infrastructure.
 */
import { ref, watch, onMounted } from 'vue'
import { updateSpaceSettings, listRemixesForFile, getSettings, getComponentConfig } from '@/api/client'
import type { SpaceInfo } from '@/api/types'
import { toErrorMessage } from '@/utils/error'
import SectionCard from '@/components/ui/SectionCard.vue'
import MediaPickerModal from '@/components/MediaPickerModal.vue'
import ColorSeedInput from '@/components/ui/ColorSeedInput.vue'
import '../../../../engine/scaffold/themes/vanilla-base/static/card-animations.css'

// Keep in sync with CARD_ANIMATIONS in engine/crates/sakka-content/src/content/space.rs
const cardAnimations = [
  { id: 'drift', label: 'Drift' },
  { id: 'aurora', label: 'Aurora' },
  { id: 'shimmer', label: 'Shimmer' },
  { id: 'mesh', label: 'Mesh' },
]

const props = defineProps<{ space: SpaceInfo }>()

const cover = ref('')
const coverDisplay = ref('')
const cardSource = ref('')
const cardAnimation = ref('')
const coverRemixId = ref<number | null>(null)
const coverVideo = ref('')
const ccBackground = ref('gradient')
const ccTitle = ref('plain')
const ccDescription = ref('hidden')
const ccFrame = ref('none')
const cardLabel = ref('')
const accentColor = ref('')

const coverRemixes = ref<{ id: number; label: string }[]>([])
// What "Theme default" currently resolves to: the effective theme's cards
// `image_style`, falling back to the renderer's hardcoded "dominant".
const themeDefaultStyle = ref('dominant')
const showCoverPicker = ref(false)
const showVideoPicker = ref(false)
const saving = ref(false)
const savedFlash = ref(false)
const error = ref('')

onMounted(async () => {
  cover.value = props.space.cover ?? ''
  coverDisplay.value = props.space.cover_display ?? ''
  cardSource.value = props.space.card_source ?? ''
  cardAnimation.value = props.space.card_animation ?? ''
  coverRemixId.value = props.space.cover_remix_id ?? null
  coverVideo.value = props.space.cover_video ?? ''
  cardLabel.value = props.space.card_label ?? ''
  accentColor.value = props.space.accent_color ?? ''
  try {
    const cc = props.space.card_custom ? JSON.parse(props.space.card_custom) : {}
    ccBackground.value = cc.background ?? 'gradient'
    ccTitle.value = cc.title ?? 'plain'
    ccDescription.value = cc.description ?? 'hidden'
    ccFrame.value = cc.frame ?? 'none'
  } catch { /* malformed blob → keep defaults */ }
  // Resolve what "Theme default" means for this space so the choice is
  // visible rather than a mystery (effective theme → cards.image_style).
  try {
    const effTheme = props.space.theme
      ?? ((await getSettings()).config.default_theme ?? 'vanilla-base')
    const cards = await getComponentConfig('cards', effTheme)
    themeDefaultStyle.value = cards.values.image_style || 'dominant'
  } catch { /* keep the renderer fallback */ }
})

watch(cover, async (file) => {
  if (!file) { coverRemixes.value = []; coverRemixId.value = null; return }
  try {
    const r = await listRemixesForFile(file)
    coverRemixes.value = r.map(rx => ({ id: rx.id, label: rx.label || 'Untitled' }))
  } catch { coverRemixes.value = [] }
}, { immediate: true })

async function save() {
  saving.value = true
  error.value = ''
  try {
    // layout is deliberately absent: the Portal tab owns page layout, and
    // resending it here would clobber a preset cleared by a sections save.
    await updateSpaceSettings(props.space.slug, {
      cover: cover.value,
      cover_display: coverDisplay.value,
      card_source: cardSource.value,
      card_animation: cardSource.value === 'animation' ? cardAnimation.value : '',
      cover_remix_id: coverRemixId.value ?? 0,
      cover_video: (
        ((coverDisplay.value === 'custom' || coverDisplay.value === 'chapter') && ccBackground.value === 'video')
        || (coverDisplay.value === 'feature' && cardSource.value === 'video')
      ) ? coverVideo.value : '',
      card_custom: coverDisplay.value === 'custom'
        ? JSON.stringify({ background: ccBackground.value, title: ccTitle.value, description: ccDescription.value, frame: ccFrame.value })
        : '',
      card_label: (coverDisplay.value === 'chapter' || coverDisplay.value === 'custom') ? cardLabel.value : '',
      accent_color: (coverDisplay.value === 'chapter' || coverDisplay.value === 'custom') ? accentColor.value : '',
    })
    savedFlash.value = true
    setTimeout(() => { savedFlash.value = false }, 1800)
  } catch (e) {
    error.value = toErrorMessage(e, 'Failed to save presentation settings')
  } finally {
    saving.value = false
  }
}
</script>

<template>
  <div class="presentation" data-testid="kanri-presentation-section">
    <SectionCard>
      <h3 class="text-xs font-semibold text-admin-muted uppercase tracking-wider mb-3">Presentation</h3>
      <div class="space-y-3">
        <div>
          <label class="text-xs text-admin-muted block mb-1">Cover Image</label>
          <div v-if="cover" class="space-y-2">
            <div class="rounded-md overflow-hidden border border-admin-border bg-admin-surface">
              <img :src="`/media/${cover}`" :alt="cover" class="w-full h-32 object-cover" />
            </div>
            <div class="flex items-center justify-between">
              <span class="text-xs text-admin-muted truncate">{{ cover }}</span>
              <button
                class="text-xs text-red-500 hover:text-red-700 bg-transparent border-none cursor-pointer p-0"
                @click="cover = ''"
              >Remove</button>
            </div>
          </div>
          <button
            class="w-full text-xs px-3 py-1.5 rounded-md border border-admin-border bg-admin-surface text-admin-fg hover:bg-admin-accent-soft cursor-pointer"
            @click="showCoverPicker = true"
          >
            {{ cover ? 'Change cover' : 'Choose from media' }}
          </button>
        </div>

        <div>
          <label class="text-xs text-admin-muted block mb-1">Card Display</label>
          <select
            v-model="coverDisplay"
            class="w-full text-sm px-2.5 py-1.5 rounded-md border border-admin-border bg-admin-surface"
            data-testid="presentation-card-display"
          >
            <option value="">Theme default ({{ themeDefaultStyle }})</option>
            <option value="dominant">Dominant — large image, text below</option>
            <option value="glass">Glass — frosted overlay on image</option>
            <option value="custom">Custom — compose background, title &amp; description</option>
            <option value="chapter">Chapter — framed panel, cover + plaque label</option>
            <option value="feature">Feature — title, tagline, cover (auto-identity if none)</option>
            <option value="banner">Banner — compact image band</option>
            <option value="tint">Tint — accent color overlay</option>
            <option value="cutout">Cutout — circular crop</option>
            <option value="none">None — text only</option>
          </select>
        </div>

        <template v-if="coverDisplay === 'feature'">
          <div>
            <label class="text-xs text-admin-muted block mb-1">Source</label>
            <select
              v-model="cardSource"
              class="w-full text-sm px-2.5 py-1.5 rounded-md border border-admin-border bg-admin-surface"
              data-testid="presentation-card-source"
            >
              <option value="">Auto — cover photo, else the generated card</option>
              <option value="og">Identity card — always the generated og:card</option>
              <option value="video">Video — a looping cover video</option>
              <option value="animation">Animation — a generated motion identity</option>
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
            <label class="text-xs text-admin-muted block mb-1">Cover Video (loops; the cover image is its poster)</label>
            <div v-if="coverVideo" class="flex items-center justify-between mb-1.5">
              <span class="text-xs text-admin-muted truncate">{{ coverVideo }}</span>
              <button class="text-xs text-red-500 hover:text-red-700 bg-transparent border-none cursor-pointer p-0" @click="coverVideo = ''">Remove</button>
            </div>
            <button
              class="w-full text-xs px-3 py-1.5 rounded-md border border-admin-border bg-admin-surface text-admin-fg hover:bg-admin-accent-soft cursor-pointer"
              @click="showVideoPicker = true"
            >
              {{ coverVideo ? 'Change video' : 'Choose video from media' }}
            </button>
          </div>
        </template>

        <template v-if="coverDisplay === 'custom'">
          <div>
            <label class="text-xs text-admin-muted block mb-1">Background</label>
            <select v-model="ccBackground" class="w-full text-sm px-2.5 py-1.5 rounded-md border border-admin-border bg-admin-surface">
              <option value="none">None — plain card</option>
              <option value="solid">Solid</option>
              <option value="gradient">Gradient (accent)</option>
              <option value="image">Image cover</option>
              <option value="video">Video cover</option>
            </select>
          </div>
          <div v-if="ccBackground === 'video'">
            <label class="text-xs text-admin-muted block mb-1">Cover Video (loops; the cover image is its poster)</label>
            <div v-if="coverVideo" class="flex items-center justify-between mb-1.5">
              <span class="text-xs text-admin-muted truncate">{{ coverVideo }}</span>
              <button class="text-xs text-red-500 hover:text-red-700 bg-transparent border-none cursor-pointer p-0" @click="coverVideo = ''">Remove</button>
            </div>
            <button
              class="w-full text-xs px-3 py-1.5 rounded-md border border-admin-border bg-admin-surface text-admin-fg hover:bg-admin-accent-soft cursor-pointer"
              @click="showVideoPicker = true"
            >
              {{ coverVideo ? 'Change video' : 'Choose video from media' }}
            </button>
          </div>
          <div>
            <label class="text-xs text-admin-muted block mb-1">Title</label>
            <select v-model="ccTitle" class="w-full text-sm px-2.5 py-1.5 rounded-md border border-admin-border bg-admin-surface">
              <option value="plain">Plain</option>
              <option value="goo">Goo highlight</option>
            </select>
            <p v-if="ccTitle === 'goo' && ccBackground === 'none'" class="text-[10px] text-amber-600 mt-1">
              Goo reads best over a media, solid, or gradient background.
            </p>
          </div>
          <div>
            <label class="text-xs text-admin-muted block mb-1">Description</label>
            <select v-model="ccDescription" class="w-full text-sm px-2.5 py-1.5 rounded-md border border-admin-border bg-admin-surface">
              <option value="hidden">Hidden</option>
              <option value="below">Below title</option>
              <option value="overlay">Bottom overlay</option>
            </select>
          </div>
          <div>
            <label class="text-xs text-admin-muted block mb-1">Frame</label>
            <select v-model="ccFrame" class="w-full text-sm px-2.5 py-1.5 rounded-md border border-admin-border bg-admin-surface">
              <option value="none">None — full-bleed overlay</option>
              <option value="panel">Panel — framed, plaque label</option>
            </select>
          </div>
        </template>

        <template v-if="coverDisplay === 'chapter' || coverDisplay === 'custom'">
          <div>
            <label class="text-xs text-admin-muted block mb-1">Kicker label (optional)</label>
            <input
              v-model="cardLabel"
              type="text"
              maxlength="40"
              placeholder="e.g. Chapter 1 — empty hides the kicker"
              class="w-full text-sm px-2.5 py-1.5 rounded-md border border-admin-border bg-admin-surface"
              data-testid="presentation-card-label"
            >
          </div>
          <div>
            <label class="text-xs text-admin-muted block mb-1">Accent color (optional)</label>
            <ColorSeedInput v-model="accentColor" data-testid="presentation-accent" />
            <p class="text-[10px] text-admin-muted mt-1">Empty inherits the theme accent.</p>
          </div>
        </template>

        <div v-if="cover">
          <label class="text-xs text-admin-muted block mb-1">Focal Point Remix</label>
          <div class="flex items-center gap-2">
            <select
              v-model.number="coverRemixId"
              class="flex-1 text-sm px-2.5 py-1.5 rounded-md border border-admin-border bg-admin-surface"
            >
              <option :value="null">None (center)</option>
              <option v-for="r in coverRemixes" :key="r.id" :value="r.id">{{ r.label }}</option>
            </select>
            <router-link
              :to="`/admin/media/remix/${encodeURIComponent(cover)}`"
              class="text-xs text-admin-accent hover:text-admin-accent whitespace-nowrap"
            >Edit</router-link>
          </div>
          <p v-if="coverRemixes.length === 0" class="text-xs text-admin-muted mt-1">
            No remixes yet —
            <router-link
              :to="`/admin/media/remix/${encodeURIComponent(cover)}`"
              class="text-admin-accent hover:text-admin-accent"
            >create one</router-link>
          </p>
        </div>

        <div class="flex items-center gap-3 pt-1">
          <button
            class="text-xs px-3.5 py-1.5 rounded-md bg-admin-accent text-white border-none cursor-pointer disabled:opacity-50"
            :disabled="saving"
            data-testid="presentation-save"
            @click="save"
          >
            {{ saving ? 'Saving…' : 'Save presentation' }}
          </button>
          <span v-if="savedFlash" class="text-xs text-green-600">Saved.</span>
          <span v-if="error" class="text-xs text-red-500">{{ error }}</span>
        </div>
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
