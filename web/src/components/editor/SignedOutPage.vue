<script setup lang="ts">
import PostPageHeader from './PostPageHeader.vue'

/** The post page's header in its signed-out state, for a post that could not load because the session ended. */
defineProps<{ spaceName: string }>()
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
