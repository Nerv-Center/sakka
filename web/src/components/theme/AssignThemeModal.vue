<script setup lang="ts">
// Assign a theme to scopes (homepage + each space). Self-contained: loads the
// space list + current assignments, toggles them, and emits `changed` so the
// opener can refetch. Unchecked scopes inherit the site default theme.
import { ref } from 'vue'
import { useI18n } from 'vue-i18n'
import {
  listSpaces, getThemeAssignments, setThemeAssignment, deleteThemeAssignment,
} from '@/api/client'
import type { SpaceInfo } from '@/api/types'
import BaseModal from '@/components/ui/BaseModal.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import { toErrorMessage } from '@/utils/error'

const { t } = useI18n()

const props = defineProps<{ theme: string }>()
const emit = defineEmits<{ close: []; changed: [] }>()

const spaces = ref<SpaceInfo[]>([])
const assignments = ref<[string, string][]>([])
const error = ref('')

async function load() {
  try {
    [spaces.value, assignments.value] = await Promise.all([listSpaces(), getThemeAssignments()])
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Failed to load spaces')
  }
}
load()

function isAssigned(scope: string): boolean {
  return assignments.value.some(([s, x]) => s === scope && x === props.theme)
}
function currentThemeFor(scope: string): string {
  const match = assignments.value.find(([s]) => s === scope)
  if (match) return match[1]
  const def = assignments.value.find(([s]) => s === 'default')
  return def ? def[1] : 'vanilla-base'
}

async function toggle(scope: string) {
  error.value = ''
  try {
    if (isAssigned(scope)) await deleteThemeAssignment(scope)
    else await setThemeAssignment(scope, props.theme)
    assignments.value = await getThemeAssignments()
    emit('changed')
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Failed to update assignment')
  }
}
</script>

<template>
  <BaseModal :title="t('theme.assignThemeModal.title', { theme })" width="440px" @close="emit('close')">
    <div class="px-5 py-4">
      <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />
      <p class="text-xs text-admin-muted mb-3">
        {{ t('theme.assignThemeModal.hint') }}
      </p>

      <!-- Homepage -->
      <div
        class="assign-row"
        :class="isAssigned('homepage') ? 'assign-row-active' : ''"
        @click="toggle('homepage')"
      >
        <input type="checkbox" :checked="isAssigned('homepage')" class="pointer-events-none accent-admin-accent">
        <div class="flex-1 min-w-0">
          <div class="text-sm font-medium">{{ t('theme.assignThemeModal.homepage') }}</div>
        </div>
        <span class="assign-current">{{ currentThemeFor('homepage') }}</span>
      </div>

      <!-- Login -->
      <div
        class="assign-row"
        :class="isAssigned('login') ? 'assign-row-active' : ''"
        @click="toggle('login')"
      >
        <input type="checkbox" :checked="isAssigned('login')" class="pointer-events-none accent-admin-accent">
        <div class="flex-1 min-w-0">
          <div class="text-sm font-medium">{{ t('theme.assignThemeModal.login') }}</div>
        </div>
        <span class="assign-current">{{ currentThemeFor('login') }}</span>
      </div>

      <!-- Invitation -->
      <div
        class="assign-row"
        :class="isAssigned('invitation') ? 'assign-row-active' : ''"
        @click="toggle('invitation')"
      >
        <input type="checkbox" :checked="isAssigned('invitation')" class="pointer-events-none accent-admin-accent">
        <div class="flex-1 min-w-0">
          <div class="text-sm font-medium">{{ t('theme.assignThemeModal.invitation') }}</div>
        </div>
        <span class="assign-current">{{ currentThemeFor('invitation') }}</span>
      </div>

      <div class="text-[10px] text-admin-muted uppercase tracking-wider mt-3 mb-1.5 px-1">{{ t('theme.assignThemeModal.spacesHeading') }}</div>

      <template v-for="sp in spaces" :key="sp.slug">
        <div
          class="assign-row"
          :class="isAssigned(`space.${sp.slug}`) ? 'assign-row-active' : ''"
          @click="toggle(`space.${sp.slug}`)"
        >
          <input type="checkbox" :checked="isAssigned(`space.${sp.slug}`)" class="pointer-events-none accent-admin-accent">
          <div class="flex-1 min-w-0">
            <div class="text-sm font-medium">{{ sp.name || sp.slug }}</div>
            <div class="text-[10px] text-admin-muted">{{ sp.space_type || 'blog' }}</div>
          </div>
          <span class="assign-current">{{ currentThemeFor(`space.${sp.slug}`) }}</span>
        </div>
      </template>

      <p v-if="spaces.length === 0" class="text-xs text-admin-muted py-3 text-center">{{ t('theme.assignThemeModal.noSpaces') }}</p>
    </div>
    <template #footer>
      <button class="btn-secondary" @click="emit('close')">{{ t('theme.assignThemeModal.done') }}</button>
    </template>
  </BaseModal>
</template>

<style scoped>
.assign-row {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  padding: 0.5rem 0.625rem;
  border-radius: 0.375rem;
  cursor: pointer;
  transition: all 0.15s;
  border: 1px solid transparent;
}
.assign-row:hover { background: var(--admin-bg); }
.assign-row-active { background: var(--admin-accent-soft); border-color: var(--admin-accent); }
.assign-current {
  font-size: 0.625rem;
  color: var(--admin-muted);
  font-family: ui-monospace, monospace;
  white-space: nowrap;
}
</style>
