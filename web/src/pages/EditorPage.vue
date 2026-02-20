<script setup lang="ts">
import { useRoute } from 'vue-router'

const route = useRoute()
const subblog = route.params.subblog as string | undefined
const category = route.params.category as string | undefined
const slug = route.params.slug as string | undefined
const isNew = !slug
</script>

<template>
  <div class="px-8 py-5 bg-white border-b border-gray-200 flex items-center gap-4 shrink-0">
    <h1 class="text-xl font-semibold text-gray-900">
      {{ isNew ? 'New Post' : 'Editor' }}
    </h1>
    <div class="flex-1"></div>
    <button class="px-3 py-1.5 text-sm rounded-md border border-gray-300 text-gray-700 hover:bg-gray-50 transition-colors">
      Save Draft
    </button>
    <button class="px-3 py-1.5 text-sm rounded-md bg-indigo-500 text-white hover:bg-indigo-600 transition-colors">
      Publish
    </button>
  </div>
  <div class="flex-1 overflow-y-auto p-8">
    <p class="text-gray-500">
      Editor will go here.
      <template v-if="slug">
        Editing: {{ subblog }}/{{ category }}/{{ slug }}
      </template>
    </p>
  </div>
</template>
