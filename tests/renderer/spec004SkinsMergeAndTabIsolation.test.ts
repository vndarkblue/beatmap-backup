/* eslint-disable vue/one-component-per-file, vue/require-prop-types */
import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'
import { createRenderer, defineComponent, h, nextTick, ref } from 'vue'
import en from '../../src/i18n/locales/en.json'
import viLocale from '../../src/i18n/locales/vi.json'
import ja from '../../src/i18n/locales/ja.json'
import type { SkinRecord, UnifiedBackupRequest_Deserialize } from '../../src/bindings/tauri'

const mockInvoke = vi.fn()
const mockListen = vi.fn(() => Promise.resolve(() => {}))

vi.mock('@tauri-apps/api/core', () => ({
  invoke: (...args: unknown[]) => mockInvoke(...args)
}))

vi.mock('@tauri-apps/api/event', () => ({
  emit: vi.fn(),
  listen: () => mockListen(),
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
import {
  buildDisplaySkins,
  isMergedSkinSelected,
  resolveEffectivePreviewSkins,
  resolveSelectedRequestSkinIds,
  toggleMergedSkinSelection,
  toggleSelectSkinsBySource
} from '../../src/composables/backup/skinMerge'
import { useUnifiedBackup } from '../../src/composables/useUnifiedBackup'
import BackupSkinsTab from '../../src/components/backup/BackupSkinsTab.vue'

interface TestNode {
  kind: 'element' | 'text' | 'comment'
  tag?: string
  text: string
  props: Record<string, unknown>
  classList: { add: () => void; remove: () => void; contains: () => boolean }
  children: TestNode[]
  parent: TestNode | null
}

function createHeadlessMount() {
  const makeNode = (kind: TestNode['kind'], tag?: string, text = ''): TestNode => ({
    kind,
    tag,
    text,
    props: {},
    classList: { add: () => {}, remove: () => {}, contains: () => false },
    children: [],
    parent: null
  })

  const { createApp } = createRenderer<TestNode, TestNode>({
    createElement: (type) => makeNode('element', type),
    createText: (text) => makeNode('text', undefined, text),
    createComment: (text) => makeNode('comment', undefined, text),
    setText: (node, text) => {
      node.text = text
    },
    setElementText: (el, text) => {
      el.children = text ? [makeNode('text', undefined, text)] : []
    },
    insert: (child, parent, anchor) => {
      child.parent = parent
      const idx = anchor ? parent.children.indexOf(anchor) : -1
      if (idx >= 0) parent.children.splice(idx, 0, child)
      else parent.children.push(child)
    },
    remove: (child) => {
      if (!child.parent) return
      const idx = child.parent.children.indexOf(child)
      if (idx >= 0) child.parent.children.splice(idx, 1)
      child.parent = null
    },
    parentNode: (node) => node.parent,
    nextSibling: (node) => {
      if (!node.parent) return null
      const idx = node.parent.children.indexOf(node)
      return idx >= 0 && idx + 1 < node.parent.children.length ? node.parent.children[idx + 1] : null
    },
    patchProp: (el, key, _prev, next) => {
      el.props[key] = next
    }
  })

  const collectText = (node: TestNode): string => {
    if (node.kind === 'text') return node.text
    return node.children.map(collectText).join(' ')
  }

  return { createApp, makeNode, collectText }
}

function makeGoldenVectorRecords(): SkinRecord[] {
  // Exact same 6-skin golden vector as `TC-11` in Rust!
  return [
    {
      id: 'stable:aaaaaaaaaaaaaaaa:WC_A',
      name: 'WhiteCat',
      creator: 'StableCreator',
      source: 'stable',
      classification: 'universal',
      fileCount: 20,
      totalBytes: 5000,
      folderOrHashPath: 'D:/osu/Skins/WC_A',
      isProtected: false,
      deletePending: false,
      normalizedName: 'whitecat',
      contentFingerprint: 'fp_shared_wc'
    },
    {
      id: 'stable:aaaaaaaaaaaaaaaa:WC_B',
      name: 'WhiteCat',
      creator: 'StableCreator',
      source: 'stable',
      classification: 'universal',
      fileCount: 20,
      totalBytes: 5000,
      folderOrHashPath: 'D:/osu/Skins/WC_B',
      isProtected: false,
      deletePending: false,
      normalizedName: 'whitecat',
      contentFingerprint: 'fp_shared_wc'
    },
    {
      id: 'lazer:11111111-1111-1111-1111-111111111111',
      name: 'WhiteCat',
      creator: 'Unknown',
      source: 'lazer',
      classification: 'partial_stable',
      fileCount: 20,
      totalBytes: 5000,
      folderOrHashPath: 'hash_a',
      isProtected: false,
      deletePending: false,
      normalizedName: 'whitecat',
      contentFingerprint: 'fp_shared_wc'
    },
    {
      id: 'lazer:22222222-2222-2222-2222-222222222222',
      name: 'WhiteCat',
      creator: 'LazerCreator',
      source: 'lazer',
      classification: 'partial_stable',
      fileCount: 20,
      totalBytes: 5000,
      folderOrHashPath: 'hash_b',
      isProtected: false,
      deletePending: false,
      normalizedName: 'whitecat',
      contentFingerprint: 'fp_shared_wc'
    },
    {
      id: 'lazer:33333333-3333-3333-3333-333333333333',
      name: 'WhiteCat',
      creator: 'LazerCreator',
      source: 'lazer',
      classification: 'partial_stable',
      fileCount: 20,
      totalBytes: 4000,
      folderOrHashPath: 'hash_c',
      isProtected: false,
      deletePending: false,
      normalizedName: 'whitecat',
      contentFingerprint: 'fp_shared_wc'
    },
    {
      id: 'stable:aaaaaaaaaaaaaaaa:WC_Conflict',
      name: 'WhiteCat',
      creator: 'Modder',
      source: 'stable',
      classification: 'universal',
      fileCount: 15,
      totalBytes: 3000,
      folderOrHashPath: 'D:/osu/Skins/WC_Conflict',
      isProtected: false,
      deletePending: false,
      normalizedName: 'whitecat',
      contentFingerprint: 'fp_different_wc'
    }
  ]
}

function flattenLocaleKeys(obj: Record<string, unknown>, prefix = ''): Record<string, string> {
  const out: Record<string, string> = {}
  for (const [k, v] of Object.entries(obj)) {
    const full = prefix ? `${prefix}.${k}` : k
    if (v && typeof v === 'object' && !Array.isArray(v)) {
      Object.assign(out, flattenLocaleKeys(v as Record<string, unknown>, full))
    } else if (typeof v === 'string') {
      out[full] = v
    }
  }
  return out
}

function extractPlaceholders(s: string): string[] {
  return Array.from(new Set(s.match(/\{[a-zA-Z0-9_]+\}/g) ?? [])).sort()
}

describe('Spec 004 — Skins Merge, Tab Isolation, Error Surfacing & i18n', () => {
  const cleanups: Array<() => void> = []

  beforeEach(() => {
    mockInvoke.mockReset()
    ;(globalThis as unknown as { window: Record<string, unknown> }).window = {
      __TAURI_INTERNALS__: {}
    }
    initTauriBridge()
  })

  afterEach(() => {
    while (cleanups.length > 0) {
      cleanups.pop()?.()
    }
    vi.restoreAllMocks()
  })

  // TC-16 (`FR-02`): 1-to-1 pairing matches backend golden vector, handles partial selection,
  // conflict flags, Quick Select, toggle transitions, and `canMerge: false`.
  it('tc16_skin_merge_one_to_one_pairing_matches_backend_handles_partial_selection_and_toggle_transitions', () => {
    const forward = makeGoldenVectorRecords()
    const reversed = [...forward].reverse()

    const displayFwd = buildDisplaySkins(forward, { mergeEnabled: true, canMerge: true })
    const displayRev = buildDisplaySkins(reversed, { mergeEnabled: true, canMerge: true })

    // Deterministic pairing regardless of input order, matching TC-11 exactly
    expect(displayFwd.map((s) => s.id)).toEqual(displayRev.map((s) => s.id))
    expect(displayFwd.map((s) => s.id)).toEqual([
      'lazer:11111111-1111-1111-1111-111111111111',
      'lazer:22222222-2222-2222-2222-222222222222',
      'lazer:33333333-3333-3333-3333-333333333333',
      'stable:aaaaaaaaaaaaaaaa:WC_Conflict'
    ])

    const pairA = displayFwd[0]!
    expect(pairA.source).toBe('both')
    expect(pairA.mergedIds).toEqual([
      'lazer:11111111-1111-1111-1111-111111111111',
      'stable:aaaaaaaaaaaaaaaa:WC_A'
    ])
    expect(displayRev[0]!.mergedIds).toEqual(pairA.mergedIds)
    // Explicitly verify 2nd pair mergedIds matches tie-break by id ASC in BOTH input orders
    const pairB = displayFwd[1]!
    expect(pairB.source).toBe('both')
    expect(pairB.mergedIds).toEqual([
      'lazer:22222222-2222-2222-2222-222222222222',
      'stable:aaaaaaaaaaaaaaaa:WC_B'
    ])
    expect(displayRev[1]!.mergedIds).toEqual(pairB.mergedIds)
    // Creator fallback when Lazer creator is "Unknown"
    expect(pairA.creator).toBe('StableCreator')

    const extraLazer = displayFwd[2]!
    expect(extraLazer.source).toBe('lazer')
    expect(extraLazer.hasNameConflict).toBe(true) // because WC_Conflict shares "whitecat" with different fp!

    // Without WC_Conflict, extra Lazer with identical fp must NOT be flagged hasNameConflict
    const noConflictList = buildDisplaySkins(forward.slice(0, 5), {
      mergeEnabled: true,
      canMerge: true
    })
    expect(noConflictList.every((s) => s.hasNameConflict === false)).toBe(true)

    // Partial selection: only S_a selected when merge OFF -> toggle merge ON -> pairA is selected,
    // request IDs expand to [L_a, S_a] without mutating raw selectedIds, toggle OFF restores [S_a]
    const rawSelected = ['stable:aaaaaaaaaaaaaaaa:WC_A']
    expect(isMergedSkinSelected(pairA, rawSelected)).toBe(true)
    const preview = resolveEffectivePreviewSkins(forward, rawSelected, {
      mergeEnabled: true,
      canMerge: true
    })
    expect(preview.map((s) => s.id)).toEqual(['lazer:11111111-1111-1111-1111-111111111111'])
    const expandedReqIds = resolveSelectedRequestSkinIds(forward, rawSelected, {
      mergeEnabled: true,
      canMerge: true
    })
    expect(expandedReqIds).toEqual([
      'lazer:11111111-1111-1111-1111-111111111111',
      'stable:aaaaaaaaaaaaaaaa:WC_A'
    ])
    expect(rawSelected).toEqual(['stable:aaaaaaaaaaaaaaaa:WC_A'])

    // Toggle checkbox adds/removes full mergedIds
    const afterUncheck = toggleMergedSkinSelection(pairA, false, expandedReqIds)
    expect(afterUncheck).toEqual([])
    const afterCheck = toggleMergedSkinSelection(pairA, true, [])
    expect(afterCheck).toEqual([
      'lazer:11111111-1111-1111-1111-111111111111',
      'stable:aaaaaaaaaaaaaaaa:WC_A'
    ])

    // Quick Select Stable includes `both` & `stable`, excludes `lazer`-only
    const quickStable = toggleSelectSkinsBySource('stable', displayFwd, [])
    expect(quickStable).toContain('lazer:11111111-1111-1111-1111-111111111111')
    expect(quickStable).toContain('stable:aaaaaaaaaaaaaaaa:WC_Conflict')
    expect(quickStable).not.toContain('lazer:33333333-3333-3333-3333-333333333333')

    // canMerge: false keeps every skin unmerged
    const singleSource = buildDisplaySkins(forward, { mergeEnabled: true, canMerge: false })
    expect(singleSource).toHaveLength(6)
  })

  // TC-17 (`FR-03`, `FR-05`, `A3`, `A4`): Unified & Standalone skins tabs isolate state,
  // Standalone refreshes all configured sources (no stale cache short-circuit), passes
  // `mergeDuplicateSkins` & expanded IDs, renders conflict badge, and surfaces Tier-1 scan errors.
  it('tc17_unified_and_standalone_skins_tabs_isolate_state_refresh_all_sources_and_surface_scan_errors', async () => {
    const records = makeGoldenVectorRecords()
    const stableRecs = records.filter((r) => r.source === 'stable')
    const lazerRecs = records.filter((r) => r.source === 'lazer')
    const scanCalls: string[] = []
    const capturedRequests: UnifiedBackupRequest_Deserialize[] = []
    let failLazerScan = false

    mockInvoke.mockImplementation((cmd: string, payload?: Record<string, unknown>) => {
      if (cmd === 'get_settings') {
        return Promise.resolve({
          osuStableDir: 'D:/osu',
          osuLazerDir: 'D:/lazer',
          language: 'en'
        })
      }
      if (cmd === 'get_cached_skins') {
        // Stale cache with ONLY Stable skins -> Standalone tab must NOT short-circuit on this!
        return Promise.resolve(stableRecs)
      }
      if (cmd === 'scan_skins') {
        const clientType = String(payload?.clientType ?? '')
        scanCalls.push(clientType)
        if (clientType === 'lazer' && failLazerScan) {
          return Promise.reject({ code: 'osu_process_running', message: 'osu!lazer is running' })
        }
        return Promise.resolve(clientType === 'stable' ? stableRecs : lazerRecs)
      }
      if (cmd === 'select_directory') {
        return Promise.resolve('D:/Backups')
      }
      if (cmd === 'run_unified_backup') {
        capturedRequests.push(payload?.request as UnifiedBackupRequest_Deserialize)
        return Promise.resolve({
          summary: {
            totalBeatmapsets: 0,
            totalBeatmaps: 0,
            totalCollections: 0,
            totalSkins: 1,
            totalScores: 0,
            totalReplays: 0,
            totalArchiveBytes: 5000,
            outputPath: 'D:/Backups/osu!backup_test'
          },
          warnings: [],
          autoSyncedSources: []
        })
      }
      return Promise.resolve([])
    })

    // 1. Mount Standalone BackupSkinsTab (dialogMode = false) AND instantiate Unified state CONCURRENTLY
    // so we prove mutating one tab never mutates the other, and clean up safely via `cleanups` in afterEach.
    const { createApp, makeNode, collectText } = createHeadlessMount()
    const root = makeNode('element', 'root')
    const app = createApp({
      render: () => h(BackupSkinsTab, { currentLocale: 'en', dialogMode: false })
    })
    ;(app.config.globalProperties as Record<string, unknown>).$t = (
      key: string,
      params?: Record<string, unknown>
    ) => (params ? `${key}:${JSON.stringify(params)}` : key)
    app.mount(root)
    cleanups.push(() => app.unmount())
    await nextTick()
    await new Promise((r) => setTimeout(r, 10))
    await nextTick()

    expect(scanCalls).toContain('stable')
    expect(scanCalls).toContain('lazer')
    expect(collectText(root)).toContain('backup.skins.conflictBadge')

    // 2. Concurrent Unified backup state stays isolated from Standalone tab & sends expanded IDs + mergeDuplicateSkins
    const unified = useUnifiedBackup({
      stableBackup: ref(true),
      lazerBackup: ref(true),
      backupOnlineIds: ref(false),
      backupLocalBeatmaps: ref(false),
      mergeCollectionNames: ref(false),
      collections: ref([]),
      selectedCollectionKeys: ref([]),
      isEstimating: ref(false),
      estimatePayload: ref(null)
    })
    await unified.loadSkinsMetadata()
    unified.includeBeatmaps.value = false
    unified.includeCollections.value = false
    unified.includeScores.value = false
    unified.includeSkins.value = true
    unified.mergeDuplicateSkins.value = true
    unified.selectedSkinIds.value = ['stable:aaaaaaaaaaaaaaaa:WC_A']
    const standaloneSnapshotBefore = collectText(root)
    await unified.handleUnifiedExport()
    await nextTick()
    expect(collectText(root)).toBe(standaloneSnapshotBefore)

    expect(capturedRequests).toHaveLength(1)
    expect(capturedRequests[0]?.mergeDuplicateSkins).toBe(true)
    expect(capturedRequests[0]?.selectedSkinIds).toContain(
      'lazer:11111111-1111-1111-1111-111111111111'
    )
    expect(capturedRequests[0]?.selectedSkinIds).toContain('stable:aaaaaaaaaaaaaaaa:WC_A')

    // 3. Tier-1 scan error must surface in UiAlert on BOTH Standalone tab AND Unified tab
    failLazerScan = true
    await unified.loadSkinsMetadata()
    expect(unified.unifiedErrorMessage.value).toContain('osu!lazer is running')

    const errRoot = makeNode('element', 'root')
    const errApp = createApp({
      render: () => h(BackupSkinsTab, { currentLocale: 'en', dialogMode: false })
    })
    ;(errApp.config.globalProperties as Record<string, unknown>).$t = (
      key: string,
      params?: Record<string, unknown>
    ) => (params ? `${key}:${JSON.stringify(params)}` : key)
    errApp.mount(errRoot)
    cleanups.push(() => errApp.unmount())
    await nextTick()
    await new Promise((r) => setTimeout(r, 10))
    await nextTick()
    expect(collectText(errRoot)).toContain('osu!lazer is running')
  })

  // TC-18 (`FR-06`): 100% i18n triangle parity AND explicit presence of the 3 new skin keys.
  it('tc18_i18n_triangle_parity_and_explicit_new_skin_keys_exist_in_all_locales', () => {
    const enFlat = flattenLocaleKeys(en as Record<string, unknown>)
    const viFlat = flattenLocaleKeys(viLocale as Record<string, unknown>)
    const jaFlat = flattenLocaleKeys(ja as Record<string, unknown>)

    const enKeys = Object.keys(enFlat).sort()
    expect(Object.keys(viFlat).sort()).toEqual(enKeys)
    expect(Object.keys(jaFlat).sort()).toEqual(enKeys)

    for (const key of enKeys) {
      expect(enFlat[key]?.trim().length, `en.${key}`).toBeGreaterThan(0)
      expect(viFlat[key]?.trim().length, `vi.${key}`).toBeGreaterThan(0)
      expect(jaFlat[key]?.trim().length, `ja.${key}`).toBeGreaterThan(0)
      expect(extractPlaceholders(viFlat[key]!)).toEqual(extractPlaceholders(enFlat[key]!))
      expect(extractPlaceholders(jaFlat[key]!)).toEqual(extractPlaceholders(enFlat[key]!))
    }

    // Explicit assertion that the 3 new Spec-004 keys exist and carry expected placeholders
    for (const [locale, map] of [
      ['en', enFlat],
      ['vi', viFlat],
      ['ja', jaFlat]
    ] as const) {
      expect((map['backup.skins.conflictBadge'] ?? '').trim().length, `${locale}.conflictBadge`).toBeGreaterThan(0)
      expect((map['backup.skins.conflictTooltip'] ?? '').trim().length, `${locale}.conflictTooltip`).toBeGreaterThan(0)
      expect((map['backup.skins.scanError'] ?? '').trim().length, `${locale}.scanError`).toBeGreaterThan(0)
      expect(extractPlaceholders(map['backup.skins.scanError'] ?? '')).toContain('{error}')
    }
  })

  // TC-25 (`FR-03`): A late scan from a previous source selection must not
  // replace the newer list or expose skins from a disabled source.
  it('tc25_stale_scan_cannot_overwrite_the_current_source_selection', async () => {
    const records = makeGoldenVectorRecords()
    const stale = { ...records[0]!, name: 'STALE_STABLE_SKIN' }
    const fresh = { ...records[2]!, name: 'FRESH_LAZER_SKIN' }
    const sources = ref({ stable: true, lazer: true })
    const deferred = { resolve: (_records: SkinRecord[]) => {} }
    const pendingStable = new Promise<SkinRecord[]>((resolve) => {
      deferred.resolve = resolve
    })
    const calls: string[] = []
    mockInvoke.mockImplementation((cmd: string, payload?: Record<string, unknown>) => {
      if (cmd === 'get_settings') {
        return Promise.resolve({ osuStableDir: 'D:/osu', osuLazerDir: 'D:/lazer', language: 'en' })
      }
      if (cmd === 'scan_skins') {
        const source = String(payload?.clientType)
        calls.push(source)
        return source === 'stable' ? pendingStable : Promise.resolve([fresh])
      }
      return Promise.resolve([])
    })
    const { createApp, makeNode, collectText } = createHeadlessMount()
    const root = makeNode('element', 'root')
    const app = createApp({ render: () => h(BackupSkinsTab, { currentLocale: 'en', dialogMode: false, sources: sources.value }) })
    ;(app.config.globalProperties as Record<string, unknown>).$t = (key: string) => key
    app.mount(root)
    cleanups.push(() => app.unmount())
    await vi.waitFor(() => expect(calls).toContain('stable'))
    sources.value = { stable: false, lazer: true }
    await vi.waitFor(() => expect(collectText(root)).toContain('FRESH_LAZER_SKIN'))
    deferred.resolve([stale])
    await new Promise((resolve) => setTimeout(resolve, 0))
    await nextTick()
    expect(collectText(root)).toContain('FRESH_LAZER_SKIN')
    expect(collectText(root)).not.toContain('STALE_STABLE_SKIN')
  })
})
