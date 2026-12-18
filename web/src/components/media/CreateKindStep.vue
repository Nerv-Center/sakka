<!-- The kind choice of Create, shown only for a list with more than one kind. -->
<script setup lang="ts">
import type { ListKind } from '@/api/tag-lists'
import { useMediaFileDetailsI18n } from '@/composables/useMediaFileDetailsI18n'
import { kindDotStyle } from '@/components/media/kind-dot'

defineProps<{ kinds: ListKind[]; busy: boolean }>()
defineEmits<{ pick: [kind: ListKind] }>()

const { t } = useMediaFileDetailsI18n()
</script>

<template>
  <div>
    <div data-testid="create-step-prompt" class="px-2.5 py-1 text-[11px] font-semibold text-admin-muted">{{ t('mediaTags.kind') }}</div>
    <button
      v-for="kind in kinds" :key="kind.id" type="button" :data-testid="`create-kind-${kind.id}`" :disabled="busy"
      class="flex w-full items-center gap-2 px-2.5 py-1.5 border-0 bg-transparent text-left text-xs text-admin-fg cursor-pointer hover:bg-admin-accent-soft disabled:opacity-60 disabled:cursor-default"
      @click="$emit('pick', kind)"
    >
      <span class="kind-dot" :style="kindDotStyle(kind.hue)" aria-hidden="true" />
      {{ kind.name }}
    </button>
  </div>
</template>
