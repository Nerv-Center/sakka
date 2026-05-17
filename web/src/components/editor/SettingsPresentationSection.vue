<script setup lang="ts">
import LicenseBlock from './LicenseBlock.vue'
import CoverBlock from './CoverBlock.vue'
</script>

<template>
  <section class="presentation-section">
    <LicenseBlock zone="panel" />
    <CoverBlock zone="panel" />
  </section>
</template>

<style scoped>
.presentation-section { padding: 4px 0; display: flex; flex-direction: column; gap: 18px; }
</style>
