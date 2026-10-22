<script setup lang="ts">
import { ref, computed, onMounted, onUnmounted } from 'vue'
import { onBeforeRouteLeave, onBeforeRouteUpdate, useRoute } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { getPage, updatePage, triggerBuild } from '@/api/client'
import type { PageFull, UpdatePageRequest } from '@/api/types'
import { toErrorMessage } from '@/utils/error'
import BaseModal from '@/components/ui/BaseModal.vue'
import ConfirmModal from '@/components/ui/ConfirmModal.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import SectionCard from '@/components/ui/SectionCard.vue'
import ToggleSwitch from '@/components/ui/ToggleSwitch.vue'

const { t } = useI18n()
const route = useRoute()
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

// The editable state as last loaded or saved, to tell whether leaving
// would lose edits.
const currentState = computed(() => JSON.stringify([title.value, mode.value, blocks.value, codeBody.value, layout.value, inNav.value, navOrder.value]))
const savedState = ref('')
const dirty = computed(() => page.value !== null && currentState.value !== savedState.value)

onMounted(async () => {
  window.addEventListener('beforeunload', _onBeforeUnload)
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
    savedState.value = currentState.value
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Failed to load page')
  } finally {
    loading.value = false
  }
})

/** Saves and rebuilds. Returns whether both succeeded. */
async function save(): Promise<boolean> {
  saving.value = true
  error.value = ''
  const sent = currentState.value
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
    savedState.value = sent
    await triggerBuild()
    saved.value = true
    setTimeout(() => { saved.value = false }, 2000)
    return true
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Failed to save')
    return false
  } finally {
    saving.value = false
  }
}

// ── Leave guard ──────────────────────────────────────────────────────

const leavePrompt = ref(false)
let resolveLeave: ((leave: boolean) => void) | null = null

function confirmLeave(): boolean | Promise<boolean> {
  if (!dirty.value) return true
  if (resolveLeave) return false
  leavePrompt.value = true
  return new Promise(resolve => { resolveLeave = resolve })
}

function finishLeave(leave: boolean) {
  leavePrompt.value = false
  resolveLeave?.(leave)
  resolveLeave = null
}

async function _handleLeaveSave() {
  finishLeave(await save())
}

function _onBeforeUnload(event: BeforeUnloadEvent) {
  if (dirty.value) { event.preventDefault(); event.returnValue = '' }
}

onBeforeRouteLeave(confirmLeave)
onBeforeRouteUpdate(confirmLeave)
onUnmounted(() => {
  window.removeEventListener('beforeunload', _onBeforeUnload)
  finishLeave(false)
})

// ── Mode switch ──────────────────────────────────────────────────────

// Only the current mode's content is saved, so switching away from a mode
// that has content would save an empty page. Ask first, and on confirm
// drop the old content so the editor shows what will be saved.
const pendingMode = ref<'block' | 'code' | null>(null)

function hasContent() {
  return mode.value === 'block' ? blocks.value.length > 0 : codeBody.value.trim() !== ''
}

function applyMode(next: 'block' | 'code') {
  if (next === 'code') blocks.value = []
  else codeBody.value = ''
  mode.value = next
}

function _onModeChange(event: Event) {
  const select = event.target as HTMLSelectElement
  const next = select.value as 'block' | 'code'
  if (next === mode.value) return
  if (!hasContent()) { applyMode(next); return }
  select.value = mode.value
  pendingMode.value = next
}

function _handleConfirmMode() {
  if (pendingMode.value) applyMode(pendingMode.value)
  pendingMode.value = null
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
  <div class="legacy-page-editor h-full flex flex-col">
    <!-- Top bar -->
    <div class="flex flex-wrap items-center justify-between gap-2 px-4 py-2.5 border-b border-admin-border flex-shrink-0">
      <div class="flex items-center gap-3 min-w-0">
        <router-link to="/pages" class="back-link text-admin-muted hover:text-admin-fg transition-colors" :aria-label="t('pages.pageEditorPage.backToPages')">
          <span class="i-carbon-arrow-left text-lg" aria-hidden="true" />
        </router-link>
        <input
          v-model="title"
          type="text"
          class="bg-transparent border-none text-base font-medium focus:outline-none text-admin-fg w-64 min-w-0"
          :placeholder="t('pages.pageEditorPage.titlePlaceholder')"
        >
        <span class="text-xs text-admin-muted shrink-0 max-w-1/2 break-all">/{{ slug }}</span>
      </div>
      <div class="flex items-center gap-2 ml-auto">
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
      <div class="editor-layout flex gap-6 p-6 max-w-4xl mx-auto">
        <!-- Main editor area -->
        <div class="flex-1 min-w-0">
          <ErrorBanner v-if="error" :message="error" dismissible @dismiss="error = ''" class="mb-4" />

          <!-- Block mode editor -->
          <template v-if="mode === 'block'">
            <div v-for="(block, i) in blocks" :key="i" class="mb-3">
              <div class="rounded-lg border border-admin-border bg-admin-surface overflow-hidden">
                <!-- Block header -->
                <div class="flex items-center justify-between px-3 py-1.5 bg-admin-bg border-b border-admin-border">
                  <span class="text-[10px] uppercase tracking-wider text-admin-muted font-medium">
                    {{ block.type }}
                  </span>
                  <div class="block-actions flex items-center gap-0.5">
                    <button class="p-1 text-admin-muted hover:text-admin-fg" :disabled="i === 0" :aria-label="t('pages.pageEditorPage.moveBlockUp')" @click="moveBlock(i, -1)">
                      <span class="i-carbon-chevron-up text-xs" aria-hidden="true" />
                    </button>
                    <button class="p-1 text-admin-muted hover:text-admin-fg" :disabled="i === blocks.length - 1" :aria-label="t('pages.pageEditorPage.moveBlockDown')" @click="moveBlock(i, 1)">
                      <span class="i-carbon-chevron-down text-xs" aria-hidden="true" />
                    </button>
                    <button class="p-1 text-admin-muted hover:text-red-400" :aria-label="t('pages.pageEditorPage.removeBlock')" @click="removeBlock(i)">
                      <span class="i-carbon-close text-xs" aria-hidden="true" />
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
                    <div class="flex flex-wrap gap-2">
                      <input v-model="(block as any).alt" type="text" class="input-base flex-1 text-sm" :placeholder="t('pages.pageEditorPage.altTextPlaceholder')">
                      <input v-model="(block as any).width" type="text" class="input-base w-24 text-sm" :placeholder="t('pages.pageEditorPage.widthPlaceholder')">
                    </div>
                    <input v-model="(block as any).caption" type="text" class="input-base w-full text-sm" :placeholder="t('pages.pageEditorPage.captionPlaceholder')">
                  </template>

                  <!-- Links block -->
                  <template v-else-if="block.type === 'links'">
                    <div class="link-list">
                      <div v-for="(item, li) in ((block as any).items || [])" :key="li" class="link-row">
                        <div class="link-fields">
                          <input v-model="item.label" type="text" class="input-base text-sm" :placeholder="t('pages.pageEditorPage.linkLabelPlaceholder')">
                          <input v-model="item.url" type="text" class="input-base text-sm" :placeholder="t('pages.pageEditorPage.linkUrlPlaceholder')">
                          <input v-model="item.icon" type="text" class="input-base text-sm" :placeholder="t('pages.pageEditorPage.linkIconPlaceholder')">
                        </div>
                        <button class="link-remove text-admin-muted hover:text-red-400 p-1" :aria-label="t('pages.pageEditorPage.removeLink')" @click="removeLinkItem(block, li as number)">
                          <span class="i-carbon-close text-xs" aria-hidden="true" />
                        </button>
                      </div>
                    </div>
                    <button class="text-xs text-admin-muted hover:text-admin-fg mt-1" @click="addLinkItem(block)">
                      {{ t('pages.pageEditorPage.addLink') }}
                    </button>
                  </template>

                  <!-- Spacer block -->
                  <template v-else-if="block.type === 'spacer'">
                    <div class="flex gap-2">
                      <label v-for="s in ['sm', 'md', 'lg']" :key="s" class="spacer-option flex items-center gap-1.5 text-sm text-admin-fg cursor-pointer">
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
                      placeholder='<iframe src="..."></iframe>'
                    />
                  </template>
                </div>
              </div>
            </div>

            <!-- Add block -->
            <div class="flex flex-wrap gap-2 mt-4">
              <button
                v-for="bt in blockTypes" :key="bt.type"
                class="flex items-center gap-1.5 px-3 py-1.5 rounded-md border border-admin-border text-xs text-admin-muted hover:text-admin-fg hover:border-admin-muted transition-colors"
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
              placeholder="<!DOCTYPE html>..."
              spellcheck="false"
            />
          </template>
        </div>

        <!-- Settings sidebar -->
        <div class="editor-settings w-56 flex-shrink-0" data-testid="page-settings">
          <SectionCard :title="t('pages.pageEditorPage.settingsTitle')">
            <div class="space-y-3 text-sm">
              <div>
                <label class="block text-xs text-admin-muted mb-1">{{ t('pages.pageEditorPage.modeLabel') }}</label>
                <select :value="mode" class="input-base w-full text-sm" @change="_onModeChange">
                  <option value="block">{{ t('pages.pageEditorPage.modeBlock') }}</option>
                  <option value="code">{{ t('pages.pageEditorPage.modeCode') }}</option>
                </select>
              </div>
              <div>
                <label class="block text-xs text-admin-muted mb-1">{{ t('pages.pageEditorPage.layoutLabel') }}</label>
                <select v-model="layout" class="input-base w-full text-sm">
                  <option value="default">{{ t('pages.pageEditorPage.layoutDefault') }}</option>
                  <option value="blank">{{ t('pages.pageEditorPage.layoutBlank') }}</option>
                </select>
              </div>
              <div class="flex items-center justify-between">
                <label class="text-xs text-admin-muted">{{ t('pages.pageEditorPage.showInNav') }}</label>
                <ToggleSwitch v-model="inNav" />
              </div>
              <div v-if="inNav">
                <label class="block text-xs text-admin-muted mb-1">{{ t('pages.pageEditorPage.navOrder') }}</label>
                <input v-model.number="navOrder" type="number" class="input-base w-full text-sm" min="0">
              </div>
            </div>
          </SectionCard>
        </div>
      </div>
    </div>

    <ConfirmModal
      v-if="pendingMode"
      :title="pendingMode === 'code' ? t('pages.pageEditorPage.switchToCodeTitle') : t('pages.pageEditorPage.switchToBlocksTitle')"
      :message="pendingMode === 'code' ? t('pages.pageEditorPage.switchToCodeMessage') : t('pages.pageEditorPage.switchToBlocksMessage')"
      :confirm-label="pendingMode === 'code' ? t('pages.pageEditorPage.switchToCode') : t('pages.pageEditorPage.switchToBlocks')"
      @confirm="_handleConfirmMode"
      @cancel="pendingMode = null"
    />

    <BaseModal v-if="leavePrompt" :title="t('pages.pageEditorPage.leaveTitle')" :dismissible="!saving" @close="finishLeave(false)">
      <template #footer>
        <button class="btn-secondary" data-testid="leave-stay" :disabled="saving" @click="finishLeave(false)">
          {{ t('pages.pageEditorPage.stay') }}
        </button>
        <button class="btn-secondary" data-testid="leave-discard" :disabled="saving" @click="finishLeave(true)">
          {{ t('pages.pageEditorPage.discard') }}
        </button>
        <button class="btn-primary" data-testid="leave-save" :disabled="saving" @click="_handleLeaveSave">
          {{ saveLabel }}
        </button>
      </template>
    </BaseModal>
  </div>
</template>

<style scoped>
/* The same named container as the section page editor, so both page editors
   switch to their narrow layout at the same width. */
.legacy-page-editor { container: page-editor / inline-size; }

/* These controls hold only an icon. As flex boxes they are the icon's size, with
   the icon centred, instead of one text line high. */
.back-link, .block-actions button, .link-remove { display: inline-flex; align-items: center; justify-content: center; }

/* Label, URL and icon share one row on a wide block and stack on a narrow one,
   with the remove button below them. input-base sets width: 100%, which gives
   a text input no minimum width, so flex-wrap alone would never wrap them. */
.link-list { container: link-list / inline-size; display: grid; gap: .5rem; }
.link-row { display: flex; flex-wrap: wrap; align-items: center; gap: .5rem; }
.link-fields { flex: 1 1 0; min-width: 0; display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1fr) 8rem; gap: .5rem; }
.link-remove { margin-left: auto; }

@container link-list (max-width: 30rem) {
  .link-fields { flex-basis: 100%; grid-template-columns: minmax(0, 1fr); }
  .link-row + .link-row { border-top: 1px solid var(--admin-border); padding-top: .5rem; }
}

@container page-editor (max-width: 800px) {
  /* Settings card below the blocks, full width, instead of beside them. */
  .editor-layout { flex-direction: column; }
  .editor-settings { width: auto; }

  /* 44px touch targets. The switch keeps its size and gets a larger hit area. */
  button:not([role="switch"]), .back-link, .spacer-option, input:not([type="radio"]), select { min-height: 44px; }
  .back-link, .block-actions button, .link-remove { min-width: 44px; }
  [role="switch"]::before { content: ""; position: absolute; inset: -12px -4px; }
}
</style>
