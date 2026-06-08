<script setup lang="ts">
import { ref, onMounted, watch } from 'vue'
import SectionCard from '@/components/ui/SectionCard.vue'
import {
  listSpaceMembers, inviteSpaceMember, deleteSpacePermission,
  type SpaceMember,
} from '@/api/client'
import { toErrorMessage } from '@/utils/error'

const props = defineProps<{ space: string }>()

const members = ref<SpaceMember[]>([])
const username = ref('')
const role = ref('author')
const error = ref('')

const roles = ['reader', 'author', 'editor', 'space-admin']

async function load() {
  error.value = ''
  try {
    members.value = await listSpaceMembers(props.space)
  } catch (e) {
    error.value = toErrorMessage(e, 'Failed to load members')
  }
}
onMounted(load)
// Reload when the active space changes: this section is reused across
// /s/<a>/settings -> /s/<b>/settings, so onMounted alone would keep showing
// space A's members.
watch(() => props.space, load)

async function invite() {
  const name = username.value.trim()
  if (!name) return
  error.value = ''
  try {
    members.value = await inviteSpaceMember(props.space, name, role.value)
    username.value = ''
  } catch (e) {
    error.value = toErrorMessage(e, `Couldn't add "${name}"`)
  }
}

async function remove(m: SpaceMember) {
  error.value = ''
  try {
    await deleteSpacePermission(props.space, m.user_id)
    members.value = members.value.filter(x => x.user_id !== m.user_id)
  } catch (e) {
    error.value = toErrorMessage(e, `Couldn't remove "${m.username}"`)
  }
}
</script>

<template>
  <SectionCard>
    <h3 class="text-xs font-semibold text-admin-muted uppercase tracking-wider mb-1">Members</h3>
    <p class="text-xs text-admin-muted mb-3">
      Invite people to this space by username and set their role. Members are
      added by exact username — a space-admin can't browse the full user list.
    </p>

    <div class="flex gap-2 mb-3">
      <input
        v-model="username"
        type="text"
        placeholder="Invite by username…"
        data-testid="invite-username"
        class="flex-1 text-sm border border-admin-border rounded-md px-2 py-1 bg-admin-surface"
        @keydown.enter.prevent="invite"
      />
      <select
        v-model="role"
        data-testid="invite-role"
        class="text-sm border border-admin-border rounded-md px-2 py-1 bg-admin-surface"
      >
        <option v-for="r in roles" :key="r" :value="r">{{ r }}</option>
      </select>
      <button
        class="px-2 py-1 text-xs bg-admin-accent-soft text-admin-accent rounded-md hover:bg-admin-accent-soft border border-admin-accent disabled:opacity-50"
        :disabled="!username.trim()"
        @click="invite"
      >Add</button>
    </div>

    <p v-if="error" class="text-xs text-red-500 mb-2">{{ error }}</p>

    <div v-if="members.length === 0" class="text-xs text-admin-muted">No other members yet.</div>
    <div v-else class="space-y-1" data-testid="member-list">
      <div
        v-for="m in members"
        :key="m.user_id"
        class="flex items-center gap-2 px-2 py-1 bg-admin-accent-soft rounded text-sm group"
      >
        <span class="font-medium text-admin-fg">{{ m.username }}</span>
        <span class="text-xs text-admin-muted capitalize">{{ m.role }}</span>
        <button
          class="ml-auto text-admin-muted hover:text-red-500 opacity-0 group-hover:opacity-100 text-xs"
          :aria-label="`Remove ${m.username}`"
          @click="remove(m)"
        >Remove</button>
      </div>
    </div>
  </SectionCard>
</template>
