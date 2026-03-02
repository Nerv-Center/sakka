import { createRouter, createWebHistory } from 'vue-router'
import { settingsSections } from '../pages/settings/sections'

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
      path: '/posts',
      name: 'posts',
      component: () => import('../pages/ContentPage.vue'),
    },
    {
      path: '/content',
      redirect: '/posts',
    },
    {
      path: '/editor/:space?/:category?/:slug?',
      name: 'editor',
      component: () => import('../pages/EditorPage.vue'),
    },
    {
      path: '/spaces',
      name: 'spaces',
      component: () => import('../pages/SpacesPage.vue'),
    },
    {
      path: '/spaces/:slug',
      name: 'space-editor',
      component: () => import('../pages/SpaceEditorPage.vue'),
    },
    {
      path: '/library',
      name: 'library',
      component: () => import('../pages/LibraryPage.vue'),
    },
    {
      path: '/library/:name',
      name: 'library-editor',
      component: () => import('../pages/LibraryEditorPage.vue'),
    },
    {
      path: '/themes',
      name: 'themes',
      component: () => import('../pages/ThemesPage.vue'),
    },
    {
      path: '/themes/:slug',
      name: 'theme-editor',
      component: () => import('../pages/ThemeEditorPage.vue'),
    },
    {
      path: '/media',
      name: 'media',
      component: () => import('../pages/MediaPage.vue'),
    },
    {
      path: '/trash',
      name: 'trash',
      component: () => import('../pages/TrashPage.vue'),
    },
    {
      path: '/settings',
      component: () => import('../pages/SettingsPage.vue'),
      redirect: '/settings/general',
      children: settingsSections.map(s => ({
        path: s.id,
        name: `settings-${s.id}`,
        component: s.component,
      })),
    },
  ],
})

export { router }
