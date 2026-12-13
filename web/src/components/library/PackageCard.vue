<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import type { PackageInfo } from '@/api/types'

const { t } = useI18n()

const props = defineProps<{
  pkg: PackageInfo
  installing?: boolean
}>()

defineEmits<{
  install: [pkg: PackageInfo]
}>()

const displayAuthors = computed(() => {
  if (!props.pkg.authors?.length) return ''
  return props.pkg.authors
    .slice(0, 2)
    .map(a => a.replace(/<[^>]+>/, '').trim())
    .join(', ') + (props.pkg.authors.length > 2 ? ` +${props.pkg.authors.length - 2}` : '')
})

function formatAge(ts: number): string {
  const diff = Date.now() / 1000 - ts
  const days = Math.floor(diff / 86400)
  if (days < 1) return 'today'
  if (days < 30) return `${days}d ago`
  const months = Math.floor(days / 30)
  if (months < 12) return `${months}mo ago`
  const years = Math.floor(months / 12)
  return `${years}y ago`
}
</script>

<template>
  <div
    class="border rounded-lg p-4 flex flex-col gap-2.5 transition-all"
    :class="pkg.installed
      ? 'border-emerald-200 bg-emerald-50/20'
      : 'border-admin-border bg-admin-surface hover:border-admin-accent hover:shadow-sm'"
  >
    <div class="flex items-start justify-between gap-2">
      <div class="min-w-0">
        <h3 class="text-sm font-semibold text-admin-fg truncate">{{ pkg.name }}</h3>
        <div class="flex items-center gap-2 mt-0.5 flex-wrap">
          <span class="text-[10px] px-1.5 py-0.5 rounded bg-admin-accent-soft text-admin-accent-text font-mono font-medium">
            v{{ pkg.version }}
          </span>
          <span v-if="pkg.license" class="text-[10px] text-admin-muted">{{ pkg.license }}</span>
          <span v-if="pkg.compiler" class="text-[10px] text-admin-muted flex items-center gap-0.5">
            <div class="i-carbon-settings text-[8px]"></div>
            {{ pkg.compiler }}+
          </span>
        </div>
      </div>
      <button
        v-if="!pkg.installed"
        class="btn-primary text-xs px-2.5 py-1 shrink-0"
        :disabled="installing"
        @click="$emit('install', pkg)"
      >
        {{ installing ? t('library.packageCard.installing') : t('library.packageCard.install') }}
      </button>
      <span v-else class="text-xs text-admin-success-text font-medium shrink-0 flex items-center gap-1">
        <div class="i-carbon-checkmark text-[10px]"></div>
        {{ t('library.packageCard.installed') }}
      </span>
    </div>

    <p class="text-xs text-admin-muted leading-relaxed line-clamp-2">{{ pkg.description }}</p>

    <div v-if="displayAuthors" class="text-[10px] text-admin-muted truncate">
      {{ t('library.packageCard.by', { authors: displayAuthors }) }}
    </div>

    <div class="flex items-end justify-between gap-2 mt-auto">
      <div v-if="(pkg.categories?.length ?? 0) > 0" class="flex flex-wrap gap-1">
        <span
          v-for="cat in pkg.categories"
          :key="cat"
          class="text-[10px] px-1.5 py-0.5 rounded-full bg-admin-surface text-admin-muted"
        >{{ cat }}</span>
      </div>
      <div v-else></div>

      <div class="flex items-center gap-2 shrink-0">
        <span v-if="pkg.updated_at" class="text-[10px] text-admin-muted">
          {{ formatAge(pkg.updated_at) }}
        </span>
        <a
          v-if="pkg.repository"
          :href="pkg.repository"
          target="_blank"
          rel="noopener"
          class="flex items-center gap-0.5 text-[10px] text-admin-muted hover:text-admin-accent transition-colors"
        >
          {{ t('library.packageCard.repo') }}
          <div class="i-carbon-logo-github text-xs"></div>
        </a>
      </div>
    </div>
  </div>
</template>
