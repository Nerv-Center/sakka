<script setup lang="ts">
import { useI18n } from 'vue-i18n'
import type { BundleInfo } from '@/api/types'

const { t } = useI18n()

defineProps<{
  bundle: BundleInfo
  installing?: boolean
}>()

defineEmits<{
  install: [bundle: BundleInfo]
  freeze: [bundle: BundleInfo, frozen: boolean]
}>()
</script>

<template>
  <div
    class="border rounded-lg p-4 flex flex-col gap-2 transition-all"
    :class="bundle.installed
      ? 'border-emerald-200 bg-emerald-50/30'
      : 'border-amber-200 bg-amber-50/20 hover:border-amber-300 hover:shadow-sm'"
    :data-bundle="bundle.slug"
  >
    <div class="flex items-start justify-between gap-2">
      <div class="min-w-0 flex items-start gap-2.5">
        <div class="w-7 h-7 rounded-md bg-admin-warning-soft flex items-center justify-center shrink-0 mt-0.5">
          <div class="i-carbon-star-filled text-xs text-admin-warning-text"></div>
        </div>
        <div class="min-w-0">
          <h3 class="text-sm font-semibold text-admin-fg truncate">{{ bundle.name }}</h3>
          <div class="flex items-center gap-1.5 flex-wrap">
            <span class="text-[10px] text-admin-muted font-mono">
              @preview/{{ bundle.package }}:{{ bundle.installed_version ?? bundle.version }}
            </span>
            <span
              v-if="bundle.update_available && !bundle.frozen"
              class="text-[10px] px-1.5 py-0.5 rounded bg-admin-accent-soft text-admin-accent-text font-medium"
            >
              {{ t('library.bundleCard.versionAvailable', { version: bundle.version }) }}
            </span>
          </div>
        </div>
      </div>
      <div class="flex items-center gap-1.5 shrink-0">
        <!-- Freeze toggle (only shown when installed) -->
        <button
          v-if="bundle.installed"
          class="p-1 rounded transition-colors"
          :class="bundle.frozen
            ? 'text-admin-warning-text bg-admin-warning-soft hover:ring-1 hover:ring-inset hover:ring-current'
            : 'text-admin-muted hover:text-admin-muted'"
          :title="bundle.frozen ? t('library.bundleCard.unfreezeTitle') : t('library.bundleCard.freezeTitle')"
          @click="$emit('freeze', bundle, !bundle.frozen)"
        >
          <div :class="bundle.frozen ? 'i-carbon-locked' : 'i-carbon-unlocked'" class="block text-sm"></div>
        </button>
        <!-- Install / Update / Installed state -->
        <button
          v-if="!bundle.installed"
          class="btn-primary text-xs px-2.5 py-1"
          :disabled="installing"
          @click="$emit('install', bundle)"
        >
          {{ installing ? t('library.bundleCard.installing') : t('library.bundleCard.install') }}
        </button>
        <button
          v-else-if="bundle.update_available && !bundle.frozen"
          class="btn-primary text-xs px-2.5 py-1"
          :disabled="installing"
          @click="$emit('install', bundle)"
        >
          {{ installing ? t('library.bundleCard.updating') : t('library.bundleCard.update') }}
        </button>
        <span v-else class="text-xs text-admin-success-text font-medium flex items-center gap-1">
          <div class="i-carbon-checkmark text-[10px]"></div>
          {{ bundle.frozen ? t('library.bundleCard.frozen') : t('library.bundleCard.installed') }}
        </span>
      </div>
    </div>
    <p class="text-xs text-admin-muted leading-relaxed">{{ bundle.description }}</p>
  </div>
</template>
