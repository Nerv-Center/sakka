import { createRouter, createWebHistory } from 'vue-router'

const router = createRouter({
  history: createWebHistory('/_admin/'),
  routes: [
    {
      path: '/',
      redirect: '/dashboard',
    },
    {
      path: '/dashboard',
      name: 'dashboard',
      component: () => import('../pages/DashboardPage.vue'),
    },
    {
      path: '/content',
      name: 'content',
      component: () => import('../pages/ContentPage.vue'),
    },
    {
      path: '/editor/:subblog?/:category?/:slug?',
      name: 'editor',
      component: () => import('../pages/EditorPage.vue'),
    },
    {
      path: '/media',
      name: 'media',
      component: () => import('../pages/MediaPage.vue'),
    },
    {
      path: '/settings',
      name: 'settings',
      component: () => import('../pages/SettingsPage.vue'),
    },
  ],
})

export { router }
