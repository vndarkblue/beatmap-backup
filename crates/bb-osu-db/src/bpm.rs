use bb_core::models::beatmap::BpmStats;
use serde::{Deserialize, Serialize};

/// Timing point as serialized in osu!.db (17 bytes: 8 bytes duration, 8 bytes offset, 1 byte inherits).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TimingPoint {
    pub bpm_duration: f64,
    pub offset: f64,
    pub inherits_bpm: bool,
}

/// Exact BPM calculation algorithm porting `CollectionManager.Core.Modules.FileIO.OsuDb.StableOsuDatabaseReader.CalculateBpmFromTimingPoints`.
///
/// Iterates backwards from `total_time_ms` to `0.0`, accumulating duration per beat length.
#[must_use]
#[allow(clippy::similar_names)]
pub fn calculate_bpm(timing_points: &[TimingPoint], total_time_ms: i32) -> BpmStats {
    const MINUTE_MS: f64 = 60_000.0;

    if timing_points.is_empty() {
        return BpmStats {
            main_bpm: 0.0,
            min_bpm: 0.0,
            max_bpm: 0.0,
        };
    }

    let mut min_bpm_len = f64::NEG_INFINITY;
    let mut max_bpm_len = f64::INFINITY;
    let mut current_bpm_length = 0.0;
    let mut last_time = f64::from(total_time_ms);
    let mut bpm_times: Vec<(f64, i32)> = Vec::new();

    for i in (0..timing_points.len()).rev() {
        let tp = &timing_points[i];

        if tp.inherits_bpm {
            current_bpm_length = tp.bpm_duration;
        }

        if current_bpm_length == 0.0 || tp.offset > last_time || (!tp.inherits_bpm && i > 0) {
            continue;
        }

        if current_bpm_length > min_bpm_len {
            min_bpm_len = current_bpm_length;
        }

        if current_bpm_length < max_bpm_len {
            max_bpm_len = current_bpm_length;
        }

        let segment_start = if i == 0 { 0.0 } else { tp.offset };
        #[allow(clippy::cast_possible_truncation)]
        let duration = (last_time - segment_start) as i32;

        if let Some(entry) = bpm_times
            .iter_mut()
            .find(|(len, _)| (*len - current_bpm_length).abs() < 1e-9)
        {
            entry.1 += duration;
        } else {
            bpm_times.push((current_bpm_length, duration));
        }

        last_time = tp.offset;
    }

    let max_bpm = if max_bpm_len.is_infinite() || max_bpm_len <= 0.0 {
        0.0
    } else {
        (MINUTE_MS / max_bpm_len).round()
    };

    let min_bpm = if min_bpm_len.is_infinite() || min_bpm_len <= 0.0 {
        0.0
    } else {
        (MINUTE_MS / min_bpm_len).round()
    };

    let main_bpm = if (max_bpm - min_bpm).abs() < 1e-9 {
        max_bpm
    } else if let Some((best_len, _)) = bpm_times.iter().max_by_key(|(_, dur)| *dur) {
        if *best_len > 0.0 {
            (MINUTE_MS / *best_len).round()
        } else {
            0.0
        }
    } else {
        0.0
    };

    BpmStats {
        main_bpm,
        min_bpm,
        max_bpm,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_empty_timing_points() {
        let stats = calculate_bpm(&[], 100_000);
        assert_eq!(stats.main_bpm, 0.0);
        assert_eq!(stats.min_bpm, 0.0);
        assert_eq!(stats.max_bpm, 0.0);
    }

    #[test]
    fn test_single_timing_point() {
        let tps = [TimingPoint {
            bpm_duration: 500.0, // 60000 / 500 = 120 BPM
            offset: 0.0,
            inherits_bpm: true,
        }];
        let stats = calculate_bpm(&tps, 60_000);
        assert_eq!(stats.main_bpm, 120.0);
        assert_eq!(stats.min_bpm, 120.0);
        assert_eq!(stats.max_bpm, 120.0);
    }
}
