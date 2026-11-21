<script setup lang="ts">
import { onBeforeUnmount } from 'vue'
import { keepPageOpenWhenSignedOut } from '../../api/http-request'
import PostPageHeader from './PostPageHeader.vue'

/** The post page's header in its signed-out state, for a post that could not load because the session ended. */
defineProps<{ spaceName: string }>()
// It offers Sign in itself, so a later 401 leaves it open.
onBeforeUnmount(keepPageOpenWhenSignedOut())
function signIn() { window.open(`${import.meta.env.BASE_URL}login`, '_blank', 'noopener') }
</script>

<template>
  <main class="managed-editor">
    <section class="managed-shell">
      <PostPageHeader :space-name="spaceName" save-state="signed_out" primary-label="publish_now" :primary-disabled="true" :blocked="true" @sign-in="signIn" />
    </section>
  </main>
</template>
<style src="./managed-editor.css"></style>
