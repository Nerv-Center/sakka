<script setup lang="ts">
import { ref, computed, onMounted } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { getPage, updatePage, deletePage, triggerBuild } from '@/api/client'
import type { PageFull, UpdatePageRequest } from '@/api/types'
import { toErrorMessage } from '@/utils/error'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import SectionCard from '@/components/ui/SectionCard.vue'
import ToggleSwitch from '@/components/ui/ToggleSwitch.vue'

const { t } = useI18n()
const route = useRoute()
const router = useRouter()
const slug = route.params.slug as string

const loading = ref(true)
const error = ref('')
const saving = ref(false)
const saved = ref(false)
const page = ref<PageFull | null>(null)

// Editable state
const title = ref('')
const mode = ref<'block' | 'code'>('block')
const blocks = ref<Record<string, unknown>[]>([])
const codeBody = ref('')
const layout = ref<'default' | 'blank'>('default')
const inNav = ref(false)
const navOrder = ref(0)

onMounted(async () => {
  try {
    page.value = await getPage(slug)
    title.value = page.value.title
    mode.value = page.value.mode as 'block' | 'code'
    layout.value = page.value.layout as 'default' | 'blank'
    inNav.value = page.value.in_nav
    navOrder.value = page.value.nav_order
    if (mode.value === 'block') {
      blocks.value = JSON.parse(page.value.body || '[]')
    } else {
      codeBody.value = page.value.body
    }
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Failed to load page')
  } finally {
    loading.value = false
  }
})

async function save() {
  saving.value = true
  error.value = ''
  try {
    const data: UpdatePageRequest = {
      title: title.value,
      mode: mode.value,
      body: mode.value === 'block' ? blocks.value : codeBody.value,
      layout: layout.value,
      in_nav: inNav.value,
      nav_order: navOrder.value,
    }
    page.value = await updatePage(slug, data)
    await triggerBuild()
    saved.value = true
    setTimeout(() => { saved.value = false }, 2000)
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Failed to save')
  } finally {
    saving.value = false
  }
}

// ── Block operations ─────────────────────────────────────────────────

const blockTypes = computed(() => [
  { type: 'text', label: t('pages.pageEditorPage.blockText'), icon: 'i-carbon-text-align-left' },
  { type: 'image', label: t('pages.pageEditorPage.blockImage'), icon: 'i-carbon-image' },
  { type: 'links', label: t('pages.pageEditorPage.blockLinks'), icon: 'i-carbon-link' },
  { type: 'spacer', label: t('pages.pageEditorPage.blockSpacer'), icon: 'i-carbon-subtract' },
  { type: 'embed', label: t('pages.pageEditorPage.blockEmbed'), icon: 'i-carbon-code' },
])

function addBlock(type: string) {
  const defaults: Record<string, Record<string, unknown>> = {
    text: { type: 'text', heading: '', body: '' },
    image: { type: 'image', src: '', alt: '', caption: '', width: '' },
    links: { type: 'links', items: [] },
    spacer: { type: 'spacer', size: 'md' },
    embed: { type: 'embed', html: '' },
  }
  blocks.value.push(defaults[type] || { type })
}

function removeBlock(index: number) {
  blocks.value.splice(index, 1)
}

function moveBlock(index: number, dir: -1 | 1) {
  const target = index + dir
  if (target < 0 || target >= blocks.value.length) return
  const temp = blocks.value[index]!
  blocks.value[index] = blocks.value[target]!
  blocks.value[target] = temp
}

// ── Links block helpers ──────────────────────────────────────────────

function addLinkItem(block: Record<string, unknown>) {
  const items = (block.items as Record<string, string>[]) || []
  items.push({ label: '', url: '', icon: '' })
  block.items = items
}

function removeLinkItem(block: Record<string, unknown>, index: number) {
  const items = (block.items as Record<string, string>[]) || []
  items.splice(index, 1)
}

const saveLabel = computed(() => saving.value ? t('pages.pageEditorPage.saving') : saved.value ? t('pages.pageEditorPage.saved') : t('pages.pageEditorPage.saveAndBuild'))
</script>

<template>
  <div class="h-full flex flex-col">
    <!-- Top bar -->
    <div class="flex items-center justify-between px-4 py-2.5 border-b border-white/10 flex-shrink-0">
      <div class="flex items-center gap-3">
        <router-link to="/pages" class="text-white/40 hover:text-white/70 transition-colors">
          <span class="i-carbon-arrow-left text-lg" />
        </router-link>
        <input
          v-model="title"
          type="text"
          class="bg-transparent border-none text-base font-medium focus:outline-none text-white/90 w-64"
          :placeholder="t('pages.pageEditorPage.titlePlaceholder')"
        >
        <span class="text-xs text-white/30">/{{ slug }}</span>
      </div>
      <div class="flex items-center gap-2">
        <button class="btn-primary text-xs" :disabled="saving" @click="save">
          {{ saveLabel }}
        </button>
      </div>
    </div>

    <!-- Content -->
    <div v-if="loading" class="flex-1 flex items-center justify-center">
      <LoadingPlaceholder />
    </div>

    <div v-else class="flex-1 overflow-y-auto">
      <div class="flex gap-6 p-6 max-w-4xl mx-auto">
        <!-- Main editor area -->
        <div class="flex-1 min-w-0">
          <ErrorBanner v-if="error" :message="error" dismissible @dismiss="error = ''" class="mb-4" />

          <!-- Block mode editor -->
          <template v-if="mode === 'block'">
            <div v-for="(block, i) in blocks" :key="i" class="mb-3">
              <div class="rounded-lg border border-white/10 bg-white/3 overflow-hidden">
                <!-- Block header -->
                <div class="flex items-center justify-between px-3 py-1.5 bg-white/3 border-b border-white/5">
                  <span class="text-[10px] uppercase tracking-wider text-white/30 font-medium">
                    {{ block.type }}
                  </span>
                  <div class="flex items-center gap-0.5">
                    <button class="p-1 text-white/20 hover:text-white/60" :disabled="i === 0" @click="moveBlock(i, -1)">
                      <span class="i-carbon-chevron-up text-xs" />
                    </button>
                    <button class="p-1 text-white/20 hover:text-white/60" :disabled="i === blocks.length - 1" @click="moveBlock(i, 1)">
                      <span class="i-carbon-chevron-down text-xs" />
                    </button>
                    <button class="p-1 text-white/20 hover:text-red-400" @click="removeBlock(i)">
                      <span class="i-carbon-close text-xs" />
                    </button>
                  </div>
                </div>

                <!-- Block body -->
                <div class="p-3 space-y-2">
                  <!-- Text block -->
                  <template v-if="block.type === 'text'">
                    <input
                      v-model="(block as any).heading"
                      type="text"
                      class="input-base w-full text-sm"
                      :placeholder="t('pages.pageEditorPage.headingPlaceholder')"
                    >
                    <textarea
                      v-model="(block as any).body"
                      class="input-base w-full text-sm min-h-24 font-mono"
                      :placeholder="t('pages.pageEditorPage.htmlContentPlaceholder')"
                    />
                  </template>

                  <!-- Image block -->
                  <template v-else-if="block.type === 'image'">
                    <input v-model="(block as any).src" type="text" class="input-base w-full text-sm" :placeholder="t('pages.pageEditorPage.imageFilenamePlaceholder')">
                    <div class="flex gap-2">
                      <input v-model="(block as any).alt" type="text" class="input-base flex-1 text-sm" :placeholder="t('pages.pageEditorPage.altTextPlaceholder')">
                      <input v-model="(block as any).width" type="text" class="input-base w-24 text-sm" :placeholder="t('pages.pageEditorPage.widthPlaceholder')">
                    </div>
                    <input v-model="(block as any).caption" type="text" class="input-base w-full text-sm" :placeholder="t('pages.pageEditorPage.captionPlaceholder')">
                  </template>

                  <!-- Links block -->
                  <template v-else-if="block.type === 'links'">
                    <div v-for="(item, li) in ((block as any).items || [])" :key="li" class="flex gap-2 items-center">
                      <input v-model="item.label" type="text" class="input-base flex-1 text-sm" :placeholder="t('pages.pageEditorPage.linkLabelPlaceholder')">
                      <input v-model="item.url" type="text" class="input-base flex-1 text-sm" :placeholder="t('pages.pageEditorPage.linkUrlPlaceholder')">
                      <input v-model="item.icon" type="text" class="input-base w-32 text-sm" :placeholder="t('pages.pageEditorPage.linkIconPlaceholder')">
                      <button class="text-white/20 hover:text-red-400 p-1" @click="removeLinkItem(block, li as number)">
                        <span class="i-carbon-close text-xs" />
                      </button>
                    </div>
                    <button class="text-xs text-white/40 hover:text-white/70 mt-1" @click="addLinkItem(block)">
                      {{ t('pages.pageEditorPage.addLink') }}
                    </button>
                  </template>

                  <!-- Spacer block -->
                  <template v-else-if="block.type === 'spacer'">
                    <div class="flex gap-2">
                      <label v-for="s in ['sm', 'md', 'lg']" :key="s" class="flex items-center gap-1.5 text-sm text-white/60 cursor-pointer">
                        <input type="radio" :value="s" v-model="(block as any).size" class="accent-admin-accent">
                        {{ s }}
                      </label>
                    </div>
                  </template>

                  <!-- Embed block -->
                  <template v-else-if="block.type === 'embed'">
                    <textarea
                      v-model="(block as any).html"
                      class="input-base w-full text-sm min-h-24 font-mono"
                      :placeholder="t('pages.pageEditorPage.embedPlaceholder')"
                    />
                  </template>
                </div>
              </div>
            </div>

            <!-- Add block -->
            <div class="flex flex-wrap gap-2 mt-4">
              <button
                v-for="bt in blockTypes" :key="bt.type"
                class="flex items-center gap-1.5 px-3 py-1.5 rounded-md border border-white/10 text-xs text-white/40 hover:text-white/70 hover:border-white/20 transition-colors"
                @click="addBlock(bt.type)"
              >
                <span :class="bt.icon" class="text-sm" />
                {{ bt.label }}
              </button>
            </div>
          </template>

          <!-- Code mode editor -->
          <template v-else>
            <textarea
              v-model="codeBody"
              class="input-base w-full font-mono text-sm min-h-[60vh]"
              :placeholder="t('pages.pageEditorPage.codePlaceholder')"
              spellcheck="false"
            />
          </template>
        </div>

        <!-- Settings sidebar -->
        <div class="w-56 flex-shrink-0">
          <SectionCard :title="t('pages.pageEditorPage.settingsTitle')">
            <div class="space-y-3 text-sm">
              <div>
                <label class="block text-xs text-white/40 mb-1">{{ t('pages.pageEditorPage.modeLabel') }}</label>
                <select v-model="mode" class="input-base w-full text-sm">
                  <option value="block">{{ t('pages.pageEditorPage.modeBlock') }}</option>
                  <option value="code">{{ t('pages.pageEditorPage.modeCode') }}</option>
                </select>
              </div>
              <div>
                <label class="block text-xs text-white/40 mb-1">{{ t('pages.pageEditorPage.layoutLabel') }}</label>
                <select v-model="layout" class="input-base w-full text-sm">
                  <option value="default">{{ t('pages.pageEditorPage.layoutDefault') }}</option>
                  <option value="blank">{{ t('pages.pageEditorPage.layoutBlank') }}</option>
                </select>
              </div>
              <div class="flex items-center justify-between">
                <label class="text-xs text-white/40">{{ t('pages.pageEditorPage.showInNav') }}</label>
                <ToggleSwitch v-model="inNav" />
              </div>
              <div v-if="inNav">
                <label class="block text-xs text-white/40 mb-1">{{ t('pages.pageEditorPage.navOrder') }}</label>
                <input v-model.number="navOrder" type="number" class="input-base w-full text-sm" min="0">
              </div>
            </div>
          </SectionCard>
        </div>
      </div>
    </div>
  </div>
</template>
