<script setup lang="ts">
import { ref, computed, watch, onMounted } from 'vue'
import { useI18n } from 'vue-i18n'
import { useListboxNavigation } from '@/composables/useListboxNavigation'
import { useEditorState } from '@/composables/useEditorState'
import { useAuth } from '@/composables/useAuth'
import {
  listShares, addShare, removeShare, listSpaceMembers,
  type SharedUser, type SpaceMember,
} from '@/api/client'
import { toErrorMessage } from '@/utils/error'
import EmptyState from '@/components/ui/EmptyState.vue'

const { t } = useI18n()
const { selectedSpace, selectedCategory, slug, postStatus, isEditing, limitedEditing } = useEditorState()
const { user } = useAuth()

// Sharing applies to a SAVED draft — it needs a slug on the server, and the
// model only shares posts whose visibility is `private` (draft).
const canShare = computed(() => postStatus.value === 'draft' && isEditing.value && !!slug.value)

const shares = ref<SharedUser[]>([])
const members = ref<SpaceMember[]>([])
const query = ref('')
const open = ref(false)
const error = ref('')

const sharedIds = computed(() => new Set(shares.value.map(s => s.user_id)))
const suggestions = computed(() => {
  const q = query.value.trim().toLowerCase()
  // The member list includes the viewer, who cannot share a draft with themselves.
  return members.value
    .filter(m => m.user_id !== user.value?.id && !sharedIds.value.has(m.user_id))
    .filter(m => !q || m.username.toLowerCase().includes(q))
    .slice(0, 8)
})

const { listId, listEl, activeIndex, activeId, optionId, _handleNavigation, _resetNavigation } = useListboxNavigation(() => suggestions.value, m => m.username)
const listVisible = computed(() => open.value && suggestions.value.length > 0)

function _closeSuggestions() {
  open.value = false
  _resetNavigation()
}

function _handleKey(event: KeyboardEvent) {
  if (event.isComposing) return
  if (_handleNavigation(event, true)) { open.value = true; return }
  if (event.key === 'Enter') {
    event.preventDefault()
    const selected = open.value ? suggestions.value[activeIndex.value] : undefined
    void add(selected?.username ?? query.value)
  } else if (event.key === 'Escape' && open.value) {
    event.preventDefault()
    event.stopPropagation()
    _closeSuggestions()
  }
}

async function load() {
  error.value = ''
  // Only its author learns who a draft is shared with.
  if (!canShare.value || limitedEditing.value) { shares.value = []; members.value = []; return }
  try {
    const [s, m] = await Promise.all([
      listShares(selectedSpace.value, selectedCategory.value, slug.value),
      // Best-effort: if the caller can't enumerate members, autocomplete is
      // simply empty — typing an exact username still works.
      listSpaceMembers(selectedSpace.value).catch(() => [] as SpaceMember[]),
    ])
    shares.value = s
    members.value = m
  } catch (e) {
    error.value = toErrorMessage(e, 'Could not load sharing. Reload the page to try again.')
  }
}

onMounted(load)
watch([canShare, limitedEditing, slug, selectedSpace, selectedCategory], load)

async function add(username: string) {
  const name = username.trim()
  if (!name) return
  error.value = ''
  try {
    shares.value = await addShare(selectedSpace.value, selectedCategory.value, slug.value, name)
    query.value = ''
    _closeSuggestions()
  } catch (e) {
    error.value = toErrorMessage(e, `Couldn't share with "${name}"`)
  }
}

async function remove(username: string) {
  error.value = ''
  try {
    shares.value = await removeShare(selectedSpace.value, selectedCategory.value, slug.value, username)
  } catch (e) {
    error.value = toErrorMessage(e, `Couldn't revoke "${username}"`)
  }
}

const initial = (name: string) => (name[0] ?? '?').toUpperCase()
</script>

<template>
  <section class="sharing-section">
    <h3 class="sec-title">{{ t('editor.settingsSharingSection.title') }}</h3>

    <template v-if="canShare">
      <p class="sec-help">
        {{ t('editor.settingsSharingSection.help') }}
      </p>

      <div class="add-row">
        <input
          v-model="query" role="combobox" aria-autocomplete="list"
          :aria-label="t('editor.settingsSharingSection.addPlaceholder')"
          :aria-expanded="listVisible" :aria-controls="listVisible ? listId : undefined"
          :aria-activedescendant="listVisible ? activeId : undefined"
          @input="open = true"
          class="add-input"
          :disabled="limitedEditing"
          type="text"
          :placeholder="t('editor.settingsSharingSection.addPlaceholder')"
          autocomplete="off"
          data-testid="share-add-input"
          @focus="open = true"
          @blur="_closeSuggestions"
          @keydown="_handleKey"
        />
        <div v-if="listVisible" ref="listEl" :id="listId" class="dropdown" role="listbox" :aria-label="t('editor.settingsSharingSection.addPlaceholder')">
          <button
            v-for="(m, index) in suggestions"
            :id="optionId(index)" role="option" :aria-selected="index === activeIndex"
            tabindex="-1" :class="{ highlighted: index === activeIndex }"
            @mousemove="activeIndex = index"
            :key="m.user_id"
            type="button"
            class="opt"
            @mousedown.prevent
            @click="add(m.username)"
          >
            <span class="avatar">{{ initial(m.username) }}</span>
            <span class="opt-name">{{ m.username }}</span>
            <span class="opt-tag">{{ t('editor.settingsSharingSection.addTag') }}</span>
          </button>
        </div>
      </div>

      <p v-if="error" class="field-error">{{ error }}</p>

      <EmptyState v-if="shares.length === 0 && !limitedEditing" compact>{{ t('editor.settingsSharingSection.notShared') }}</EmptyState>
      <div v-else-if="shares.length > 0" class="shared-list" data-testid="share-list">
        <div v-for="u in shares" :key="u.user_id" class="shared-row">
          <span class="avatar">{{ initial(u.username) }}</span>
          <span class="name">{{ u.username }}</span>
          <span class="role">{{ t('editor.settingsSharingSection.canRead') }}</span>
          <button
            type="button"
            class="remove"
            :aria-label="t('editor.settingsSharingSection.revoke', { username: u.username })"
            @click="remove(u.username)"
          >×</button>
        </div>
      </div>
    </template>

    <div v-else-if="!isEditing" class="info-note">
      {{ t('editor.settingsSharingSection.saveDraftFirst') }}
    </div>
    <div v-else class="info-note">
      {{ t('editor.settingsSharingSection.publishedNote') }}
    </div>
  </section>
</template>

<style scoped>
.opt.highlighted { background: var(--admin-accent-soft); outline: 1px solid var(--admin-accent); outline-offset: -1px; }
.sharing-section { padding: 4px 0; max-width: 460px; }
.sec-title { font-size: 15px; font-weight: 600; color: var(--admin-fg); margin-bottom: 4px; }
.sec-help { font-size: 12px; color: var(--admin-muted); line-height: 1.6; margin-bottom: 16px; }

.add-row { position: relative; margin-bottom: 12px; }
.add-input {
  width: 100%; border: 1px solid var(--admin-border); border-radius: 8px;
  padding: 8px 12px; background: var(--admin-surface); color: var(--admin-fg);
  font-size: 13px; font-family: inherit;
}
.add-input:disabled { opacity: .5; }
.add-input:focus { outline: none; border-color: var(--admin-accent); box-shadow: 0 0 0 3px var(--admin-accent-soft); }

.dropdown {
  position: absolute; top: calc(100% + 4px); left: 0; right: 0; z-index: 10;
  background: var(--admin-surface); border: 1px solid var(--admin-border);
  border-radius: 8px; box-shadow: 0 8px 24px rgba(0,0,0,.12); padding: 4px;
}
.opt {
  display: flex; align-items: center; gap: 8px; width: 100%;
  padding: 7px 10px; border: none; background: transparent; border-radius: 6px;
  font-size: 13px; color: var(--admin-fg); cursor: pointer; text-align: left;
}
.opt:hover { background: var(--admin-accent-soft); }
.opt-name { flex: 1; }
.opt-tag { font-size: 10px; color: var(--admin-muted); }

.shared-list { display: flex; flex-direction: column; gap: 6px; }
.shared-row {
  display: flex; align-items: center; gap: 10px; padding: 8px 10px;
  background: var(--admin-surface); border: 1px solid var(--admin-border);
  border-radius: 8px; font-size: 13px;
}
.shared-row .name { font-weight: 500; color: var(--admin-fg); }
.shared-row .role { font-size: 11px; color: var(--admin-muted); }
.shared-row .remove {
  margin-left: auto; border: none; background: transparent; color: var(--admin-muted);
  cursor: pointer; font-size: 16px; line-height: 1; padding: 2px 7px; border-radius: 5px;
}
.shared-row .remove:hover { background: color-mix(in srgb, var(--admin-danger) 12%, transparent); color: var(--admin-danger-text); }

.avatar {
  width: 22px; height: 22px; border-radius: 999px; flex-shrink: 0;
  background: var(--admin-accent-soft); color: var(--admin-accent-text);
  display: flex; align-items: center; justify-content: center; font-size: 11px; font-weight: 600;
}

.field-error { font-size: 11px; color: var(--admin-danger-text); margin: -4px 0 10px; }
.info-note {
  font-size: 12px; color: var(--admin-muted); line-height: 1.6;
  background: var(--admin-surface); border: 1px solid var(--admin-border);
  border-radius: 8px; padding: 14px 16px;
}
</style>
