import fs from 'fs'
import os from 'os'
import path from 'path'
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import {
  extractTier1FolderBeatmapsetId,
  resolveStableFolderBeatmapsetId
} from '../../src/services/stableFolderScanner'

describe('stableFolderScanner (Issue #16 folder BeatmapSet ID resolution)', () => {
  let tempRoot: string
  let songsPath: string

  beforeEach(() => {
    tempRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'stable-folder-scanner-'))
    songsPath = path.join(tempRoot, 'Songs')
    fs.mkdirSync(songsPath, { recursive: true })
  })

  afterEach(() => {
    fs.rmSync(tempRoot, { recursive: true, force: true })
  })

  const createBeatmapFolder = (folderName: string, osuFiles: Record<string, string>): string => {
    const dir = path.join(songsPath, folderName)
    fs.mkdirSync(dir, { recursive: true })
    for (const [fileName, content] of Object.entries(osuFiles)) {
      fs.writeFileSync(path.join(dir, fileName), content, 'utf-8')
    }
    return dir
  }

  // TC-01: Pure numeric folder name (Nekoha ID-only .osz extraction)
  it('TC-01: recognizes pure numeric folder names on the Tier 1 fast path without reading .osu files', () => {
    fs.mkdirSync(path.join(songsPath, '123456'))
    expect(extractTier1FolderBeatmapsetId('123456')).toBe(123456)
    expect(resolveStableFolderBeatmapsetId(songsPath, '123456')).toBe(123456)
  })

  // TC-02: Standard osu!stable folder names and duplicate download suffixes
  it('TC-02: recognizes standard "<id> Artist - Title" and "<id> (1)" duplicate folder names', () => {
    fs.mkdirSync(path.join(songsPath, '123456 Artist - Title'))
    fs.mkdirSync(path.join(songsPath, '123456 (1)'))

    expect(resolveStableFolderBeatmapsetId(songsPath, '123456 Artist - Title')).toBe(123456)
    expect(resolveStableFolderBeatmapsetId(songsPath, '123456 (1)')).toBe(123456)
  })

  // TC-03: Mirror no-video "n" prefix before ID (BeatConnect / mirror variant)
  it('TC-03: recognizes "n<id>" and "n<id> Artist - Title" folders when verified by inner .osu BeatmapSetID', () => {
    const osuContent = [
      'osu file format v14',
      '[Metadata]',
      'Title:Marine Blue',
      'Artist:Sasaki Sayaka',
      'Version:Insane',
      'BeatmapID:999001',
      'BeatmapSetID:654321',
      '[HitObjects]'
    ].join('\r\n')

    createBeatmapFolder('n654321', { 'diff.osu': osuContent })
    createBeatmapFolder('n654321 Sasaki Sayaka - Marine Blue', { 'diff.osu': osuContent })

    expect(resolveStableFolderBeatmapsetId(songsPath, 'n654321')).toBe(654321)
    expect(resolveStableFolderBeatmapsetId(songsPath, 'n654321 Sasaki Sayaka - Marine Blue')).toBe(
      654321
    )
  })

  // TC-04: Mirror no-video "n" suffix, bracketed ID, and underscore separator variants
  it('TC-04: recognizes "<id>n", "<id>n Title", "[<id>] Title", and "<id>_1" variants verified by .osu BeatmapSetID', () => {
    const osuContent = [
      'osu file format v14',
      '[Metadata]',
      'BeatmapID:888001',
      'BeatmapSetID:654321'
    ].join('\r\n')

    const variants = ['654321n', '654321n Artist - Title', '[654321] Artist - Title', '654321_1']

    for (const variant of variants) {
      createBeatmapFolder(variant, { 'insane.osu': osuContent })
      expect(resolveStableFolderBeatmapsetId(songsPath, variant)).toBe(654321)
    }
  })

  // TC-05: Legacy osu! file format (v3-v9) lacking BeatmapSetID line
  it('TC-05: accepts Tier 2 candidate ID for legacy v3-v9 .osu files that predate the BeatmapSetID metadata field', () => {
    const legacyV9Osu = [
      'osu file format v9',
      '[Metadata]',
      'Title:Classic 2009 Beatmap',
      'Artist:Retro Mapper',
      'Creator:peppy',
      'Version:Hard',
      '[TimingPoints]',
      '0,500,4,1,0,100,1,0',
      '[HitObjects]'
    ].join('\r\n')

    createBeatmapFolder('n182958 Old Map', { 'hard.osu': legacyV9Osu })

    expect(resolveStableFolderBeatmapsetId(songsPath, 'n182958 Old Map')).toBe(182958)
  })

  // TC-06: Authoritative .osu BeatmapSetID overrides mismatched Tier 2 prefix
  it('TC-06: returns the authoritative .osu BeatmapSetID when positive and different from Tier 2 candidate prefix', () => {
    const osuContent = [
      'osu file format v14',
      '[Metadata]',
      'BeatmapID:555111',
      'BeatmapSetID:222222'
    ].join('\r\n')

    createBeatmapFolder('n111111 Renamed Folder', { 'map.osu': osuContent })

    expect(resolveStableFolderBeatmapsetId(songsPath, 'n111111 Renamed Folder')).toBe(222222)
  })

  // TC-07: Adversarial false-positive defense for unsubmitted local maps
  it('TC-07: returns null when Tier 2 folder contains unsubmitted local .osu metadata (BeatmapSetID <= 0 or BeatmapID <= 0 without SetID)', () => {
    createBeatmapFolder('n100 My Custom Song', {
      'custom.osu': 'osu file format v14\r\n[Metadata]\r\nBeatmapID:-1\r\nBeatmapSetID:-1\r\n'
    })
    createBeatmapFolder('123_custom', {
      'custom.osu': 'osu file format v14\r\n[Metadata]\r\nBeatmapID:0\r\nBeatmapSetID:0\r\n'
    })
    createBeatmapFolder('n200 Unsubmitted Draft', {
      'draft.osu': 'osu file format v14\r\n[Metadata]\r\nBeatmapID:0\r\nVersion:Test\r\n'
    })

    expect(resolveStableFolderBeatmapsetId(songsPath, 'n100 My Custom Song')).toBeNull()
    expect(resolveStableFolderBeatmapsetId(songsPath, '123_custom')).toBeNull()
    expect(resolveStableFolderBeatmapsetId(songsPath, 'n200 Unsubmitted Draft')).toBeNull()
  })

  // TC-08: Non-ID local folders, empty folders without .osu files, and invalid zero ID
  it('TC-08: returns null for pure local folder names, empty candidate folders without .osu files, and zero ID prefix', () => {
    createBeatmapFolder('Camellia - Custom Practice', {
      'practice.osu': 'osu file format v14\r\n[Metadata]\r\nTitle:Custom Practice\r\n'
    })
    createBeatmapFolder('n999999', {
      'background.jpg': 'not-an-osu-file'
    })
    createBeatmapFolder('0 InvalidZero', {
      'zero.osu': 'osu file format v14\r\n'
    })

    expect(resolveStableFolderBeatmapsetId(songsPath, 'Camellia - Custom Practice')).toBeNull()
    expect(resolveStableFolderBeatmapsetId(songsPath, 'n999999')).toBeNull()
    expect(resolveStableFolderBeatmapsetId(songsPath, '0 InvalidZero')).toBeNull()
  })
})
