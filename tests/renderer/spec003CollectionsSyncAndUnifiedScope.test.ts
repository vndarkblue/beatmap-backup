/* eslint-disable vue/one-component-per-file, vue/require-prop-types */
import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'
import { computed, createRenderer, defineComponent, h, nextTick, ref } from 'vue'
import en from '../../src/i18n/locales/en.json'
import viLocale from '../../src/i18n/locales/vi.json'
import ja from '../../src/i18n/locales/ja.json'
import type {
  CollectionInfo,
  UnifiedBackupRequest_Deserialize,
  UnifiedBackupResult
} from '../../src/bindings/tauri'

const mockInvoke = vi.fn()
const listeners = new Map<string, Array<(event: { payload: unknown }) => void>>()
const mockListen = vi.fn((eventName: string, cb: (event: { payload: unknown }) => void) => {
  const arr = listeners.get(eventName) ?? []
  arr.push(cb)
  listeners.set(eventName, arr)
  return Promise.resolve(() => {
    const cur = listeners.get(eventName)
    if (!cur) return
    const idx = cur.indexOf(cb)
    if (idx >= 0) cur.splice(idx, 1)
  })
})

vi.mock('@tauri-apps/api/core', () => ({
  invoke: (...args: unknown[]) => mockInvoke(...args)
}))

vi.mock('@tauri-apps/api/event', () => ({
  emit: vi.fn(),
  listen: (eventName: string, cb: (event: { payload: unknown }) => void) =>
    mockListen(eventName, cb),
  once: vi.fn().mockResolvedValue(() => {}),
  emitTo: vi.fn()
}))

vi.mock('@tauri-apps/api/window', () => ({
  getCurrentWindow: () => ({
    minimize: vi.fn(),
    toggleMaximize: vi.fn(),
    close: vi.fn(),
    isMaximized: vi.fn().mockResolvedValue(false),
    onResized: vi.fn().mockResolvedValue(() => {})
  })
}))

vi.mock('vue-i18n', () => ({
  useI18n: () => ({
    t: (key: string, params?: Record<string, unknown>) =>
      params ? `${key}:${JSON.stringify(params)}` : key
  })
}))

vi.mock('reka-ui', () => {
  const passThrough = (name: string, tag = 'div') =>
    defineComponent({
      name,
      inheritAttrs: false,
      setup(_, { slots, attrs }) {
        return () => h(tag, attrs, slots.default?.())
      }
    })
  return {
    SwitchRoot: defineComponent({
      name: 'SwitchRoot',
      props: ['modelValue', 'disabled'],
      emits: ['update:modelValue'],
      setup(props, { slots, attrs, emit }) {
        return () =>
          h(
            'button',
            {
              ...attrs,
              type: 'button',
              role: 'switch',
              'aria-checked': Boolean(props.modelValue),
              disabled: Boolean(props.disabled),
              onClick: () => emit('update:modelValue', !props.modelValue)
            },
            slots.default?.()
          )
      }
    }),
    SwitchThumb: passThrough('SwitchThumb', 'span'),
    CheckboxRoot: passThrough('CheckboxRoot', 'button'),
    CheckboxIndicator: passThrough('CheckboxIndicator', 'span'),
    TooltipProvider: passThrough('TooltipProvider'),
    TooltipRoot: passThrough('TooltipRoot'),
    TooltipTrigger: passThrough('TooltipTrigger'),
    TooltipPortal: passThrough('TooltipPortal'),
    TooltipContent: passThrough('TooltipContent'),
    TooltipArrow: passThrough('TooltipArrow', 'span'),
    injectTooltipProviderContext: () => null,
    ProgressRoot: passThrough('ProgressRoot'),
    ProgressIndicator: passThrough('ProgressIndicator')
  }
})

import { initTauriBridge } from '../../src/bridge/tauriBridge'
import { useCollectionPreview } from '../../src/composables/backup/useCollectionPreview'
import { useUnifiedBackup } from '../../src/composables/useUnifiedBackup'
import BackupCollectionsTab from '../../src/components/backup/BackupCollectionsTab.vue'

interface TestNode {
  kind: 'element' | 'text' | 'comment'
  tag?: string
  text: string
  props: Record<string, unknown>
  classList: { add: () => void; remove: () => void; contains: () => boolean }
  children: TestNode[]
  parent: TestNode | null
}

function createInMemoryStorage(): Storage {
  const store = new Map<string, string>()
  return {
    get length() {
      return store.size
    },
    clear: () => {
      store.clear()
    },
    getItem: (key: string) => store.get(key) ?? null,
    key: (index: number) => Array.from(store.keys())[index] ?? null,
    removeItem: (key: string) => {
      store.delete(key)
    },
    setItem: (key: string, value: string) => {
      store.set(key, String(value))
    }
  }
}

function createTestHostRenderer() {
  const noopClassList = { add: () => {}, remove: () => {}, contains: () => false }
  const createEl = (tag: string): TestNode => ({
    kind: 'element',
    tag,
    text: '',
    props: {},
    classList: noopClassList,
    children: [],
    parent: null
  })
  const teleportTarget = createEl('body')
  const insertNode = (child: TestNode, parent: TestNode, anchor: TestNode | null | undefined) => {
    if (child.parent) {
      const oldIdx = child.parent.children.indexOf(child)
      if (oldIdx >= 0) child.parent.children.splice(oldIdx, 1)
    }
    child.parent = parent
    if (anchor) {
      const idx = parent.children.indexOf(anchor)
      if (idx >= 0) {
        parent.children.splice(idx, 0, child)
        return
      }
    }
    parent.children.push(child)
  }
  const renderer = createRenderer<TestNode, TestNode>({
    createElement: (type) => createEl(type),
    createText: (text) => ({
      kind: 'text',
      text,
      props: {},
      classList: noopClassList,
      children: [],
      parent: null
    }),
    createComment: (text) => ({
      kind: 'comment',
      text,
      props: {},
      classList: noopClassList,
      children: [],
      parent: null
    }),
    setText: (node, text) => {
      node.text = text
    },
    setElementText: (node, text) => {
      node.children = [
        { kind: 'text', text, props: {}, classList: noopClassList, children: [], parent: node }
      ]
    },
    parentNode: (node) => node.parent,
    nextSibling: (node) => {
      if (!node.parent) return null
      const idx = node.parent.children.indexOf(node)
      return idx >= 0 && idx + 1 < node.parent.children.length
        ? node.parent.children[idx + 1]
        : null
    },
    insert: insertNode,
    remove: (child) => {
      if (!child.parent) return
      const idx = child.parent.children.indexOf(child)
      if (idx >= 0) child.parent.children.splice(idx, 1)
      child.parent = null
    },
    patchProp: (el, key, _prev, next) => {
      el.props[key] = next
    },
    querySelector: () => teleportTarget,
    setScopeId: (el, id) => {
      el.props[id] = ''
    },
    cloneNode: (el) => ({
      ...el,
      props: { ...el.props },
      children: [...el.children],
      parent: null
    }),
    insertStaticContent: (content, parent, anchor) => {
      const n = createEl('static')
      n.text = content
      insertNode(n, parent, anchor)
      return [n, n]
    }
  })

  const root = createEl('root')
  return { renderer, root }
}

function getText(node: TestNode): string {
  if (node.kind === 'text') return node.text
  return node.children.map(getText).join('')
}

function findAll(node: TestNode, predicate: (n: TestNode) => boolean): TestNode[] {
  const out: TestNode[] = []
  if (predicate(node)) out.push(node)
  for (const child of node.children) {
    out.push(...findAll(child, predicate))
  }
  return out
}

function flattenKeys(obj: Record<string, unknown>, prefix = ''): Record<string, string> {
  const result: Record<string, string> = {}
  for (const key of Object.keys(obj)) {
    const fullKey = prefix ? `${prefix}.${key}` : key
    const val = obj[key]
    if (typeof val === 'object' && val !== null && !Array.isArray(val)) {
      Object.assign(result, flattenKeys(val as Record<string, unknown>, fullKey))
    } else {
      result[fullKey] = String(val)
    }
  }
  return result
}

function extractPlaceholders(text: string): string[] {
  const matches = text.match(/\{[a-zA-Z0-9_]+\}/g)
  return matches ? [...new Set(matches)].sort() : []
}

async function flushMicrotasks(rounds = 6): Promise<void> {
  for (let i = 0; i < rounds; i++) {
    await Promise.resolve()
    await nextTick()
  }
}

describe('Spec 003 — Collections Sync, Scoped Retry-404, Cooldown 429 & Unified Scope (TC-17 to TC-20)', () => {
  const cleanups: Array<() => void> = []

  beforeEach(() => {
    vi.clearAllMocks()
    listeners.clear()
    cleanups.length = 0
    Object.defineProperty(globalThis, 'window', {
      value: globalThis,
      writable: true,
      configurable: true
    })
    Object.defineProperty(globalThis, 'localStorage', {
      value: createInMemoryStorage(),
      writable: true,
      configurable: true
    })
    if (typeof globalThis.requestAnimationFrame !== 'function') {
      Object.defineProperty(globalThis, 'requestAnimationFrame', {
        value: () => 0,
        writable: true,
        configurable: true
      })
    }
    initTauriBridge()
  })

  afterEach(() => {
    while (cleanups.length > 0) {
      const fn = cleanups.pop()
      fn?.()
    }
    listeners.clear()
  })

  // TC-17 (`FR-01`, `BUG-08`): `backupBridge.previewCollections` preserves real SQLite status
  // counts (never hardcoded 0) and deduplicates both `mapCount` and all 4 status counts when
  // merging Stable + Lazer collections sharing overlapping MD5s.
  it('tc17_preview_collections_uses_real_counts_and_deduplicates_merged_md5s', async () => {
    const stableCol: CollectionInfo = {
      name: 'SharedFav',
      source: 'stable',
      beatmapCount: 3,
      beatmapsetCount: 1,
      missingCount: 2,
      resolvedOnlineCount: 1,
      notFoundCount: 0,
      pendingCount: 1,
      resolvedOnlineMd5s: ['md5_online_shared'],
      notFoundMd5s: [],
      pendingMd5s: ['md5_pending_shared'],
      md5List: ['md5_local_stable', 'md5_online_shared', 'md5_pending_shared']
    }
    const lazerCol: CollectionInfo = {
      name: 'SharedFav',
      source: 'lazer',
      beatmapCount: 3,
      beatmapsetCount: 0,
      missingCount: 3,
      resolvedOnlineCount: 1,
      notFoundCount: 1,
      pendingCount: 1,
      resolvedOnlineMd5s: ['md5_online_shared'],
      notFoundMd5s: ['md5_404_lazer'],
      pendingMd5s: ['md5_pending_shared'],
      md5List: ['md5_online_shared', 'md5_pending_shared', 'md5_404_lazer']
    }

    mockInvoke.mockImplementation((cmd: string, payload?: { source?: string }) => {
      if (cmd === 'get_collections') {
        return Promise.resolve(payload?.source === 'stable' ? [stableCol] : [lazerCol])
      }
      return Promise.reject(new Error(`Unexpected IPC command: ${cmd}`))
    })

    const splitRes = await window.electronAPI.backup.previewCollections({
      stable: true,
      lazer: true,
      mergeMode: 'split'
    })
    expect(splitRes.collections).toHaveLength(2)
    expect(splitRes.collections[0]?.pendingCount).toBe(1)
    expect(splitRes.collections[1]?.apiNotFoundCount).toBe(1)

    const mergedRes = await window.electronAPI.backup.previewCollections({
      stable: true,
      lazer: true,
      mergeMode: 'merge'
    })
    expect(mergedRes.collections).toHaveLength(1)
    const merged = mergedRes.collections[0]!
    expect(merged.mapCount).toBe(4)
    expect(merged.resolvedCount).toBe(2)
    expect(merged.pendingCount).toBe(1)
    expect(merged.apiNotFoundCount).toBe(1)
    expect(merged.missingLocalCount).toBe(3)
    expect(mergedRes.syncStatus.resolved).toBe(2)
    expect(mergedRes.syncStatus.pending).toBe(1)
    expect(mergedRes.syncStatus.notFound).toBe(1)
    expect(mergedRes.syncStatus.missingLocal).toBe(3)
  })

  // TC-18 (`FR-01`, `FR-06`, `BUG-08`, Q3): Mounts `BackupCollectionsTab.vue` wired to
  // `useCollectionPreview`; clicks the real Sync button -> HTTP 429 disables the button, displays
  // countdown on the mounted DOM without throwing, and refreshes `get_collections`; clicks the
  // real Retry-404 button on a non-cooling tab -> sends scoped `retryNotFound: true`.
  it('tc18_collections_tab_handles_429_cooldown_refreshes_preview_and_retries_404_scoped', async () => {
    const syncCalls: unknown[] = []
    let previewCalls = 0
    mockInvoke.mockImplementation((cmd: string, payload?: { options?: unknown }) => {
      if (cmd === 'get_collections') {
        previewCalls += 1
        return Promise.resolve([
          {
            name: 'InScope',
            source: 'stable',
            beatmapCount: 4,
            beatmapsetCount: 2,
            missingCount: 2,
            resolvedOnlineCount: 1,
            notFoundCount: 1,
            pendingCount: 0,
            resolvedOnlineMd5s: ['m_online'],
            notFoundMd5s: ['m_404'],
            pendingMd5s: [],
            md5List: ['m_l1', 'm_l2', 'm_online', 'm_404']
          } satisfies CollectionInfo
        ])
      }
      if (cmd === 'sync_missing_collection_maps') {
        syncCalls.push(payload?.options)
        return Promise.resolve({
          resolvedCount: 2,
          notFoundCount: 1,
          failedCount: 0,
          missingLocalCount: 5,
          rateLimited: true,
          retryAfterMs: 90_000
        })
      }
      return Promise.reject(new Error(`Unexpected IPC command: ${cmd}`))
    })

    const mountTab = async () => {
      const stable = ref(true)
      const lazer = ref(false)
      const isSourceSelected = computed(() => stable.value || lazer.value)
      const mergeMode = computed<'merge' | 'split'>(() => 'split')
      const preview = useCollectionPreview({
        stableBackup: stable,
        lazerBackup: lazer,
        isSourceSelected,
        mergeMode,
        t: (k) => k,
        onPreviewApplied: () => {}
      })
      cleanups.push(() => preview.teardownPreview())

      const Host = defineComponent({
        setup() {
          return () =>
            h(BackupCollectionsTab, {
              currentLocale: 'en',
              modelValueStable: stable.value,
              modelValueLazer: lazer.value,
              modelValueOnlineIds: true,
              modelValueLocalBeatmaps: false,
              modelValueMergeCollectionNames: false,
              modelValueSelectedKeys: preview.selectedCollectionKeys.value,
              collections: preview.collections.value,
              sortedCollections: preview.sortedCollections.value,
              allCollectionsSelected: preview.allCollectionsSelected.value,
              isCollectionSelectionIndeterminate: preview.isCollectionSelectionIndeterminate.value,
              collectionReadErrors: preview.collectionReadErrors.value,
              syncStatus: preview.syncStatus.value,
              isSyncing: preview.isSyncing.value,
              isLoadingCollections: preview.isLoadingCollections.value,
              canTriggerSync: preview.canTriggerSync.value,
              isSyncCoolingDown: preview.isSyncCoolingDown.value,
              syncCooldownRemainingSeconds: preview.syncCooldownRemainingSeconds.value,
              sortKey: preview.sortKey.value,
              getSortIndicator: preview.getSortIndicator,
              getSourceLabel: preview.getSourceLabel,
              estimateMessage: '',
              estimateError: false,
              isEstimating: false,
              canExport: true,
              isExporting: false,
              localExportProgress: { current: 0, total: 0, percent: 0, currentBeatmap: '' },
              statusMessage: '',
              isSuccess: false,
              onSyncMissing: () => {
                void preview.syncMissingNow()
              },
              onRetryNotFound: () => {
                void preview.retryNotFoundNow()
              }
            })
        }
      })

      const { renderer, root } = createTestHostRenderer()
      const app = renderer.createApp(Host)
      Object.assign(app.config.globalProperties, {
        $t: (key: string, params?: unknown) =>
          params && typeof params === 'object' ? `${key}:${JSON.stringify(params)}` : key
      })
      app.mount(root)
      cleanups.push(() => app.unmount())

      preview.scheduleCollectionPreviewLoad({ immediate: true, minLoadingMs: 0 })
      await flushMicrotasks(12)
      return { preview, root }
    }

    // (a) Click the REAL Sync button -> 429 cooldown updates mounted button & refreshes preview
    const first = await mountTab()
    const findSyncButton = (root: TestNode) =>
      findAll(
        root,
        (n) =>
          n.kind === 'element' &&
          n.tag === 'button' &&
          getText(n).includes('backup.collection.syncNow')
      )[0]

    const syncBtn = findSyncButton(first.root)
    expect(syncBtn, 'Sync button must render in mounted BackupCollectionsTab').toBeDefined()

    const previewBefore = previewCalls
    await (syncBtn?.props.onClick as (() => unknown) | undefined)?.()
    await flushMicrotasks(12)

    expect(first.preview.syncCooldownRemainingSeconds.value).toBeGreaterThan(0)
    expect(first.preview.isSyncCoolingDown.value).toBe(true)
    expect(previewCalls).toBeGreaterThan(previewBefore)
    const syncBtnAfter = findSyncButton(first.root)
    expect(Boolean(syncBtnAfter?.props.disabled)).toBe(true)
    expect(getText(syncBtnAfter!)).toContain('backup.collection.secondsShort')

    // (b) Click the REAL Retry-404 button on a fresh non-cooling tab -> sends scoped retryNotFound
    const second = await mountTab()
    const retryBtn = findAll(
      second.root,
      (n) =>
        n.kind === 'element' &&
        n.tag === 'button' &&
        getText(n).includes('backup.collection.retryNotFound')
    )[0]
    expect(retryBtn, 'Retry 404 button must render when notFound > 0').toBeDefined()

    const syncCountBeforeRetry = syncCalls.length
    await (retryBtn?.props.onClick as (() => unknown) | undefined)?.()
    await flushMicrotasks(12)

    expect(syncCalls.length).toBe(syncCountBeforeRetry + 1)
    expect(syncCalls[syncCalls.length - 1]).toEqual({
      retryNotFound: true,
      sources: ['stable'],
      selectedCollectionKeys: ['stable:InScope']
    })
  })

  // TC-19 (`FR-04`, `FR-05`, `BUG-16`, `BUG-17`, Q2): `useUnifiedBackup` separates Beatmaps &
  // Collections scope across BOTH Full Bundle and Lite Manifest modes (including `0/N` and
  // Beatmaps-OFF in BOTH modes), and `onLocalExportProgress` listens to `multi-backup-progress-event`.
  it('tc19_unified_backup_isolates_full_and_lite_scopes_handles_zero_and_forwards_progress', async () => {
    const unifiedCalls: UnifiedBackupRequest_Deserialize[] = []
    mockInvoke.mockImplementation(
      (cmd: string, payload?: { request?: UnifiedBackupRequest_Deserialize }) => {
        if (cmd === 'select_directory') return Promise.resolve('D:/Backups')
        if (cmd === 'select_save_backup_file') return Promise.resolve('D:/Backups/lite.bbak')
        if (cmd === 'run_unified_backup') {
          unifiedCalls.push(payload!.request!)
          return Promise.resolve({
            summary: {
              totalBeatmapsets: 1,
              totalBeatmaps: 1,
              totalCollections: 1,
              totalSkins: 0,
              totalScores: 0,
              totalReplays: 0,
              totalArchiveBytes: 0,
              outputPath: 'D:/Backups/out'
            },
            warnings: [],
            autoSyncedSources: []
          } satisfies UnifiedBackupResult)
        }
        return Promise.reject(new Error(`Unexpected IPC command: ${cmd}`))
      }
    )

    const collections = ref([
      {
        key: 'stable:Fav',
        name: 'Fav',
        source: 'stable' as const,
        mapCount: 2,
        resolvedCount: 2,
        pendingCount: 0,
        apiNotFoundCount: 0,
        missingLocalCount: 0
      }
    ])
    const selectedCollectionKeys = ref<string[]>(['stable:Fav'])

    const unified = useUnifiedBackup({
      stableBackup: ref(true),
      lazerBackup: ref(false),
      backupOnlineIds: ref(true),
      backupLocalBeatmaps: ref(false),
      mergeCollectionNames: ref(true),
      collections,
      selectedCollectionKeys,
      isEstimating: ref(false),
      estimatePayload: ref(null)
    })

    // (a) Full Bundle: Beatmaps ON + Collections ON -> filterBeatmapsByCollections: false
    unified.outputFormat.value = 'bundle'
    unified.includeBeatmaps.value = true
    unified.includeCollections.value = true
    unified.includeSkins.value = false
    unified.includeScores.value = false
    await unified.handleUnifiedExport()
    expect(unifiedCalls[0]?.filterBeatmapsByCollections).toBe(false)
    expect(unifiedCalls[0]?.includeBeatmaps).toBe(true)
    expect(unifiedCalls[0]?.includeCollections).toBe(true)

    // (b) Full Bundle: 0/N collections deselected -> effectiveCollectionCount === 0, selectedCollectionKeys: []
    selectedCollectionKeys.value = []
    expect(unified.effectiveCollectionCount.value).toBe(0)
    await unified.handleUnifiedExport()
    expect(unifiedCalls[1]?.selectedCollectionKeys).toEqual([])
    expect(unifiedCalls[1]?.filterBeatmapsByCollections).toBe(false)

    // (c) Full Bundle: Beatmaps OFF + Collections ON
    selectedCollectionKeys.value = ['stable:Fav']
    unified.includeBeatmaps.value = false
    unified.includeCollections.value = true
    await unified.handleUnifiedExport()
    expect(unifiedCalls[2]?.includeBeatmaps).toBe(false)
    expect(unifiedCalls[2]?.includeCollections).toBe(true)
    expect(unifiedCalls[2]?.backupOnlineIds).toBe(true)
    expect(unifiedCalls[2]?.selectedCollectionKeys).toEqual(['stable:Fav'])

    // (d) Lite Manifest: Beatmaps ON + Collections ON -> filterBeatmapsByCollections: false
    unified.outputFormat.value = 'manifest'
    unified.includeBeatmaps.value = true
    unified.includeCollections.value = true
    await unified.handleUnifiedExport()
    expect(unifiedCalls[3]?.filterBeatmapsByCollections).toBe(false)
    expect(unifiedCalls[3]?.includeBeatmaps).toBe(true)
    expect(unifiedCalls[3]?.includeCollections).toBe(true)

    // (e) Lite Manifest: 0/N collections deselected -> selectedCollectionKeys: []
    selectedCollectionKeys.value = []
    await unified.handleUnifiedExport()
    expect(unifiedCalls[4]?.selectedCollectionKeys).toEqual([])
    expect(unifiedCalls[4]?.filterBeatmapsByCollections).toBe(false)

    // (f) Lite Manifest: Beatmaps OFF + Collections ON -> includeBeatmaps: false, includeCollections: true
    selectedCollectionKeys.value = ['stable:Fav']
    unified.includeBeatmaps.value = false
    unified.includeCollections.value = true
    await unified.handleUnifiedExport()
    expect(unifiedCalls[5]?.includeBeatmaps).toBe(false)
    expect(unifiedCalls[5]?.includeCollections).toBe(true)
    expect(unifiedCalls[5]?.backupOnlineIds).toBe(true)
    expect(unifiedCalls[5]?.selectedCollectionKeys).toEqual(['stable:Fav'])

    // (g) Progress event forwarding from multi-backup-progress-event (stage === 'beatmaps')
    const seenProgress: Array<{ current: number; total: number; percent: number }> = []
    const unsub = window.electronAPI.backup.onLocalExportProgress((p) => {
      seenProgress.push({ current: p.current, total: p.total, percent: p.percent })
    })
    cleanups.push(unsub)
    await flushMicrotasks()
    const cbs = listeners.get('multi-backup-progress-event') ?? []
    expect(cbs.length).toBeGreaterThan(0)
    for (const cb of cbs) {
      cb({
        payload: {
          stage: 'beatmaps',
          current: 5,
          total: 10,
          itemName: 'BeatmapSet 5/10',
          bytesWritten: 1024
        }
      })
    }
    expect(seenProgress).toEqual([{ current: 5, total: 10, percent: 50 }])
  })

  // TC-20 (`FR-06`): 100% key & `{placeholder}` triangle parity across `en`, `vi`, `ja` including
  // BOTH the new Retry-404 key and the rate-limit cooldown message key (`{seconds}`).
  it('tc20_i18n_triangle_parity_with_collection_retry_and_cooldown_keys', () => {
    const flatEn = flattenKeys(en as Record<string, unknown>)
    const flatVi = flattenKeys(viLocale as Record<string, unknown>)
    const flatJa = flattenKeys(ja as Record<string, unknown>)

    const enKeys = Object.keys(flatEn).sort()
    expect(Object.keys(flatVi).sort()).toEqual(enKeys)
    expect(Object.keys(flatJa).sort()).toEqual(enKeys)

    for (const key of enKeys) {
      expect(flatEn[key]?.trim(), `EN "${key}" empty`).not.toBe('')
      expect(flatVi[key]?.trim(), `VI "${key}" empty`).not.toBe('')
      expect(flatJa[key]?.trim(), `JA "${key}" empty`).not.toBe('')
      const pEn = extractPlaceholders(flatEn[key] || '')
      expect(extractPlaceholders(flatVi[key] || ''), `VI placeholders "${key}"`).toEqual(pEn)
      expect(extractPlaceholders(flatJa[key] || ''), `JA placeholders "${key}"`).toEqual(pEn)
    }

    const requiredKeys = [
      'backup.collection.retryNotFound',
      'backup.collection.rateLimitedCooldown'
    ]
    for (const k of requiredKeys) {
      expect(flatEn[k]?.trim(), `Missing EN key ${k}`).toBeTruthy()
      expect(flatVi[k]?.trim(), `Missing VI key ${k}`).toBeTruthy()
      expect(flatJa[k]?.trim(), `Missing JA key ${k}`).toBeTruthy()
    }
    expect(extractPlaceholders(flatEn['backup.collection.rateLimitedCooldown'] || '')).toContain(
      '{seconds}'
    )
  })
})
