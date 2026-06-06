<script setup lang="ts">
import { ref, computed, watch, onMounted } from 'vue'
import { useEditorState } from '@/composables/useEditorState'
import {
  listShares, addShare, removeShare, listSpaceMembers,
  type SharedUser, type SpaceMember,
} from '@/api/client'
import { toErrorMessage } from '@/utils/error'

const { selectedSpace, selectedCategory, slug, postStatus, isEditing } = useEditorState()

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
  return members.value
    .filter(m => !sharedIds.value.has(m.user_id))
    .filter(m => !q || m.username.toLowerCase().includes(q))
    .slice(0, 8)
})

async function load() {
  error.value = ''
  if (!canShare.value) { shares.value = []; members.value = []; return }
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
    error.value = toErrorMessage(e, 'Failed to load sharing')
  }
}

onMounted(load)
watch([canShare, slug, selectedSpace, selectedCategory], load)

async function add(username: string) {
  const name = username.trim()
  if (!name) return
  error.value = ''
  try {
    shares.value = await addShare(selectedSpace.value, selectedCategory.value, slug.value, name)
    query.value = ''
    open.value = false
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
    <h3 class="sec-title">Share this draft</h3>

    <template v-if="canShare">
      <p class="sec-help">
        Only you can see this draft. Add people to give them read-only access.
        Sharing is revoked automatically when you publish.
      </p>

      <div class="add-row">
        <input
          v-model="query"
          class="add-input"
          type="text"
          placeholder="Add a person by username…"
          autocomplete="off"
          data-testid="share-add-input"
          @focus="open = true"
          @blur="open = false"
          @keydown.enter.prevent="add(query)"
          @keydown.esc="open = false"
        />
        <div v-if="open && suggestions.length" class="dropdown">
          <button
            v-for="m in suggestions"
            :key="m.user_id"
            type="button"
            class="opt"
            @mousedown.prevent="add(m.username)"
          >
            <span class="avatar">{{ initial(m.username) }}</span>
            <span class="opt-name">{{ m.username }}</span>
            <span class="opt-tag">add</span>
          </button>
        </div>
      </div>

      <p v-if="error" class="field-error">{{ error }}</p>

      <div v-if="shares.length === 0" class="empty">Not shared with anyone yet.</div>
      <div v-else class="shared-list" data-testid="share-list">
        <div v-for="u in shares" :key="u.user_id" class="shared-row">
          <span class="avatar">{{ initial(u.username) }}</span>
          <span class="name">{{ u.username }}</span>
          <span class="role">can read</span>
          <button
            type="button"
            class="remove"
            :aria-label="`Revoke ${u.username}`"
            @click="remove(u.username)"
          >×</button>
        </div>
      </div>
    </template>

    <div v-else-if="!isEditing" class="info-note">
      Save the draft first — then you can share it with specific people.
    </div>
    <div v-else class="info-note">
      This post is published, so it's visible per its visibility setting and
      per-person sharing doesn't apply. Switch it back to a draft to share privately.
    </div>
  </section>
</template>

<style scoped>
.sharing-section { padding: 4px 0; max-width: 460px; }
.sec-title { font-size: 15px; font-weight: 600; color: var(--admin-text, #1a1a2e); margin-bottom: 4px; }
.sec-help { font-size: 12px; color: var(--admin-muted); line-height: 1.6; margin-bottom: 16px; }

.add-row { position: relative; margin-bottom: 12px; }
.add-input {
  width: 100%; border: 1px solid var(--admin-border); border-radius: 8px;
  padding: 8px 12px; background: var(--admin-surface); color: var(--admin-text, inherit);
  font-size: 13px; font-family: inherit;
}
.add-input:focus { outline: none; border-color: var(--admin-accent); box-shadow: 0 0 0 3px var(--admin-accent-soft); }

.dropdown {
  position: absolute; top: calc(100% + 4px); left: 0; right: 0; z-index: 10;
  background: var(--admin-surface); border: 1px solid var(--admin-border);
  border-radius: 8px; box-shadow: 0 8px 24px rgba(0,0,0,.12); padding: 4px;
}
.opt {
  display: flex; align-items: center; gap: 8px; width: 100%;
  padding: 7px 10px; border: none; background: transparent; border-radius: 6px;
  font-size: 13px; color: var(--admin-text, inherit); cursor: pointer; text-align: left;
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
.shared-row .name { font-weight: 500; color: var(--admin-text, inherit); }
.shared-row .role { font-size: 11px; color: var(--admin-muted); }
.shared-row .remove {
  margin-left: auto; border: none; background: transparent; color: var(--admin-muted);
  cursor: pointer; font-size: 16px; line-height: 1; padding: 2px 7px; border-radius: 5px;
}
.shared-row .remove:hover { background: #fef2f2; color: var(--admin-danger); }

.avatar {
  width: 22px; height: 22px; border-radius: 999px; flex-shrink: 0;
  background: var(--admin-accent-soft); color: var(--admin-accent);
  display: flex; align-items: center; justify-content: center; font-size: 11px; font-weight: 600;
}

.empty {
  font-size: 12px; color: var(--admin-muted); padding: 14px 12px;
  border: 1px dashed var(--admin-border); border-radius: 8px; text-align: center;
}
.field-error { font-size: 11px; color: var(--admin-danger); margin: -4px 0 10px; }
.info-note {
  font-size: 12px; color: var(--admin-muted); line-height: 1.6;
  background: var(--admin-surface); border: 1px solid var(--admin-border);
  border-radius: 8px; padding: 14px 16px;
}
</style>
