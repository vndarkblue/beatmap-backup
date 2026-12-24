import { createRouter, createWebHashHistory } from 'vue-router'
import Backup from './components/Backup.vue'

// Define route types
export interface RouteItem {
  title: string
  icon: string
  to: string
  name: string
}

export const primaryRoutes: RouteItem[] = [
  {
    title: 'navigation.backup',
    icon: '$contentSaveOutline',
    to: '/backup',
    name: 'backup'
  },
  {
    title: 'navigation.restore',
    icon: '$backupRestore',
    to: '/restore',
    name: 'restore'
  }
]

export const utilityRoutes: RouteItem[] = [
  {
    title: 'navigation.settings',
    icon: '$cog',
    to: '/settings',
    name: 'settings'
  }
]

// Define routes with metadata
export const routes: RouteItem[] = [...primaryRoutes, ...utilityRoutes]

const router = createRouter({
  history: createWebHashHistory(),
  routes: [
    {
      path: '/',
      redirect: '/backup'
    },
    {
      path: '/backup',
      name: 'backup',
      component: Backup
    },
    {
      path: '/restore',
      alias: '/download',
      name: 'restore',
      component: () => import('./components/Download.vue')
    },
    {
      path: '/settings',
      name: 'settings',
      component: () => import('./components/Settings.vue')
    },
    {
      path: '/filter',
      name: 'filter',
      redirect: () => ({ path: '/backup', query: { mode: 'tools', tab: 'beatmaps' } })
    }
  ]
})

// Add navigation guard to ensure proper route handling
router.beforeEach((_to, from, next) => {
  // Proceed immediately on initial boot to render the first screen without delay
  if (!from.name) {
    next()
    return
  }
  // Force a small delay on tab switch to ensure proper state updates
  setTimeout(() => {
    next()
  }, 0)
})

export default router
