import { describe, it, expect, vi, beforeEach } from 'vitest'
import {
  classifyBeatmapset,
  OnlineBeatmapService,
  type OnlineBeatmapsetMetadata
} from '../../src/services/onlineBeatmapService'

describe('OnlineBeatmapService', () => {
  describe('classifyBeatmapset', () => {
    const mockOnlineRanked: OnlineBeatmapsetMetadata = {
      beatmapsetId: 100,
      status: 1, // Ranked
      lastUpdated: '2023-01-01T00:00:00Z',
      diffs: [
        { beatmapId: 101, diffName: 'Easy', md5: 'hash-easy' },
        { beatmapId: 102, diffName: 'Hard', md5: 'hash-hard' }
      ]
    }

    const mockOnlinePending: OnlineBeatmapsetMetadata = {
      beatmapsetId: 200,
      status: 0, // Pending
      lastUpdated: '2024-05-01T00:00:00Z',
      diffs: [
        { beatmapId: 201, diffName: 'Normal', md5: 'hash-normal-v2' },
        { beatmapId: 202, diffName: 'Insane', md5: 'hash-insane-v2' }
      ]
    }

    it('classifies as unsubmitted if online metadata is missing or 404', () => {
      const res = classifyBeatmapset({
        localDiffs: [{ beatmapId: 101, diffName: 'Easy', md5: 'hash-easy' }],
        onlineMeta: null
      })
      expect(res.category).toBe('export_osz')
      expect(res.reason).toBe('unsubmitted')
    })

    it('classifies as custom_diff if any local diff has beatmapId <= 0', () => {
      const res = classifyBeatmapset({
        localDiffs: [
          { beatmapId: 101, diffName: 'Easy', md5: 'hash-easy' },
          { beatmapId: 0, diffName: 'My Custom Practice', md5: 'hash-custom' }
        ],
        onlineMeta: mockOnlineRanked
      })
      expect(res.category).toBe('export_osz')
      expect(res.reason).toBe('custom_diff')
    })

    it('classifies as custom_diff if a local diff does not exist in online set', () => {
      const res = classifyBeatmapset({
        localDiffs: [
          { beatmapId: 101, diffName: 'Easy', md5: 'hash-easy' },
          { beatmapId: 999, diffName: 'Foreign Diff', md5: 'hash-foreign' }
        ],
        onlineMeta: mockOnlineRanked
      })
      expect(res.category).toBe('export_osz')
      expect(res.reason).toBe('custom_diff')
    })

    it('classifies as custom_diff if diff name has osu-trainer speed change patterns', () => {
      const res = classifyBeatmapset({
        localDiffs: [
          { beatmapId: 101, diffName: 'Easy [1.2x]', md5: 'hash-trainer' },
          { beatmapId: 102, diffName: 'Hard', md5: 'hash-hard' }
        ],
        onlineMeta: mockOnlineRanked
      })
      expect(res.category).toBe('export_osz')
      expect(res.reason).toBe('custom_diff')
    })

    it('classifies as clean when all local diffs match online IDs and MD5s exactly', () => {
      const res = classifyBeatmapset({
        localDiffs: [
          { beatmapId: 101, diffName: 'Easy', md5: 'hash-easy' },
          { beatmapId: 102, diffName: 'Hard', md5: 'hash-hard' }
        ],
        onlineMeta: mockOnlineRanked
      })
      expect(res.category).toBe('keep_id')
      expect(res.reason).toBe('clean')
    })

    it('classifies as ranked_modified when a ranked map has an MD5 mismatch', () => {
      const res = classifyBeatmapset({
        localDiffs: [
          { beatmapId: 101, diffName: 'Easy', md5: 'user-edited-hash' },
          { beatmapId: 102, diffName: 'Hard', md5: 'hash-hard' }
        ],
        onlineMeta: mockOnlineRanked
      })
      expect(res.category).toBe('export_osz')
      expect(res.reason).toBe('ranked_modified')
    })

    it('classifies as upstream_updated and keeps ID if preferIdForUpstreamUpdated is true (default)', () => {
      const res = classifyBeatmapset({
        localDiffs: [
          { beatmapId: 201, diffName: 'Normal', md5: 'hash-normal-v1' }, // old version
          { beatmapId: 202, diffName: 'Insane', md5: 'hash-insane-v1' }
        ],
        onlineMeta: mockOnlinePending,
        preferIdForUpstreamUpdated: true
      })
      expect(res.category).toBe('keep_id')
      expect(res.reason).toBe('upstream_updated')
    })

    it('classifies as upstream_updated and exports OSZ if preferIdForUpstreamUpdated is false', () => {
      const res = classifyBeatmapset({
        localDiffs: [
          { beatmapId: 201, diffName: 'Normal', md5: 'hash-normal-v1' },
          { beatmapId: 202, diffName: 'Insane', md5: 'hash-insane-v1' }
        ],
        onlineMeta: mockOnlinePending,
        preferIdForUpstreamUpdated: false
      })
      expect(res.category).toBe('export_osz')
      expect(res.reason).toBe('upstream_updated')
    })
  })

  describe('OnlineBeatmapService network fetch & fallback', () => {
    beforeEach(() => {
      vi.restoreAllMocks()
    })

    it('fetches and parses Cheesegull format from primary mirror', async () => {
      const mockFetch = vi.fn().mockResolvedValue({
        ok: true,
        status: 200,
        json: async () => ({
          SetID: 555,
          RankedStatus: 1,
          LastUpdate: '2024-01-01T00:00:00Z',
          ChildrenBeatmaps: [
            { BeatmapID: 5551, DiffName: 'Normal', FileMD5: 'MD5_NORMAL' },
            { BeatmapID: 5552, DiffName: 'Hard', FileMD5: 'MD5_HARD' }
          ]
        })
      })
      global.fetch = mockFetch

      const service = new OnlineBeatmapService()
      const meta = await service.getBeatmapsetMetadata(555)

      expect(meta).not.toBeNull()
      expect(meta?.beatmapsetId).toBe(555)
      expect(meta?.status).toBe(1)
      expect(meta?.diffs).toHaveLength(2)
      expect(meta?.diffs[0].md5).toBe('md5_normal')
    })

    it('falls back to osu.direct when primary fails', async () => {
      const mockFetch = vi
        .fn()
        .mockRejectedValueOnce(new Error('Network error on Mino'))
        .mockResolvedValueOnce({
          ok: true,
          status: 200,
          json: async () => ({
            SetID: 666,
            RankedStatus: 2,
            LastUpdate: '2024-02-01T00:00:00Z',
            ChildrenBeatmaps: [{ BeatmapID: 6661, DiffName: 'Insane', FileMD5: 'MD5_INSANE' }]
          })
        })
      global.fetch = mockFetch

      const service = new OnlineBeatmapService()
      const meta = await service.getBeatmapsetMetadata(666)

      expect(meta).not.toBeNull()
      expect(meta?.beatmapsetId).toBe(666)
      expect(mockFetch).toHaveBeenCalledTimes(2)
    })

    it('returns null on 404 not found', async () => {
      const mockFetch = vi.fn().mockResolvedValue({
        ok: false,
        status: 404
      })
      global.fetch = mockFetch

      const service = new OnlineBeatmapService()
      const meta = await service.getBeatmapsetMetadata(9999999)

      expect(meta).toBeNull()
    })
  })
})
