<script lang="ts">
export type Person = { name: string; username: string }
</script>
<script setup lang="ts">
import { computed } from 'vue'
import { usePostPageI18n } from '../../composables/usePostPageI18n'

/** Who is signed in `now`, when that is known, and who has to sign in for the page to work again. */
const props = defineProps<{ now?: Person | null; expected: Person }>()
const { t } = usePostPageI18n()
const rows = computed(() => [
  ...(props.now ? [{ caption: t('signedOutDialog.signedInNow'), person: props.now, now: true }] : []),
  { caption: t('signedOutDialog.signInAs'), person: props.expected, now: false },
])
</script>

<template>
  <div class="signed-out-accounts">
    <div v-for="row in rows" :key="row.caption" class="signed-out-account" :class="{ now: row.now }">
      <span class="face" aria-hidden="true">{{ row.person.name.charAt(0).toUpperCase() }}</span>
      <div class="who"><div class="caption">{{ row.caption }}</div><div class="name">{{ row.person.name }}</div><div class="username">{{ t('signedOutDialog.username', { username: row.person.username }) }}</div></div>
    </div>
  </div>
</template>

<style scoped>
.signed-out-accounts { overflow: hidden; border: 1px solid var(--admin-border); border-radius: 6px; background: var(--admin-bg); }
.signed-out-account { display: grid; grid-template-columns: auto minmax(0, 1fr); gap: 12px; align-items: center; padding: 12px 14px; }
.signed-out-account + .signed-out-account { border-top: 1px solid var(--admin-border); }
.signed-out-account .face { display: grid; place-items: center; width: 36px; height: 36px; border: 2px solid var(--admin-accent); border-radius: 50%; font: 600 16px/1 var(--admin-font-display); }
.signed-out-account.now { background: var(--admin-surface); }
.signed-out-account.now .face { border: 1px solid var(--admin-control-border); color: var(--admin-muted); }
.signed-out-account .caption { color: var(--admin-muted); font-size: 11px; }
.signed-out-account .name { font-weight: 600; overflow-wrap: anywhere; }
.signed-out-account.now .name { font-weight: 500; }
.signed-out-account .username { color: var(--admin-muted); font: 12px/1.4 ui-monospace, monospace; overflow-wrap: anywhere; }
</style>
