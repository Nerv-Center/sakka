<script setup lang="ts">
import { useI18n } from 'vue-i18n'

defineProps<{
  slug: string
  license: string | null
  /** Site-level default license. Shown as the placeholder when license is null. */
  defaultLicense?: string | null
  /** The user may change none of these. */
  limited?: boolean
}>()

const emit = defineEmits<{
  'rename-slug': []
  'change-license': []
  'delete': []
}>()

const { t } = useI18n()
</script>

<template>
  <div class="note-info">
    <div class="row">
      <span class="label">{{ t('editor.metaRail.noteInfo.slug') }}</span>
      <code class="value">{{ slug }}</code>
      <button class="link-btn" :disabled="limited" @click="emit('rename-slug')" data-testid="note-info-rename">
        {{ t('editor.metaRail.noteInfo.rename') }}
      </button>
    </div>
    <div class="row">
      <span class="label">{{ t('editor.metaRail.noteInfo.license') }}</span>
      <span class="value">{{ license || defaultLicense || t('editor.metaRail.noteInfo.licenseNone') }}</span>
      <button class="link-btn" :disabled="limited" @click="emit('change-license')" data-testid="note-info-license">
        {{ t('editor.metaRail.noteInfo.change') }}
      </button>
    </div>
    <div class="danger">
      <button class="danger-btn" :disabled="limited" @click="emit('delete')" data-testid="note-info-delete">
        {{ t('editor.metaRail.noteInfo.deleteNote') }}
      </button>
    </div>
  </div>
</template>

<style scoped>
.note-info {
  padding: 6px 14px 12px;
  font-size: 12px;
  color: var(--admin-fg);
}
.row {
  display: grid;
  grid-template-columns: 70px 1fr auto;
  align-items: center;
  gap: 8px;
  padding: 4px 0;
}
.label {
  font-size: 10.5px;
  text-transform: uppercase;
  letter-spacing: 0.06em;
  color: var(--admin-muted);
  font-weight: 600;
}
.value {
  font-size: 11.5px;
  color: var(--admin-muted);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
code.value {
  font-family: ui-monospace, 'JetBrains Mono', monospace;
  background: var(--admin-bg);
  padding: 1px 6px;
  border-radius: 3px;
}
.link-btn {
  background: transparent;
  border: none;
  cursor: pointer;
  font-size: 11px;
  color: var(--admin-accent);
  padding: 0;
}
.link-btn:disabled, .danger-btn:disabled { opacity: .5; cursor: default; }
.link-btn:hover:not(:disabled) { text-decoration: underline; }
.danger {
  margin-top: 10px;
  padding-top: 10px;
  border-top: 1px solid var(--admin-border);
}
.danger-btn {
  background: transparent;
  border: 1px solid var(--admin-border);
  border-radius: 4px;
  cursor: pointer;
  font-size: 11px;
  color: var(--admin-danger-text);
  padding: 5px 10px;
}
.danger-btn:hover:not(:disabled) {
  background: #fef2f2;
  border-color: var(--admin-danger);
}
</style>
