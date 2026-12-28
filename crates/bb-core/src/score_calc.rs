//! Score calculations and .NET timestamp conversions.

use chrono::{DateTime, NaiveDate, SecondsFormat, Utc};

const MOD_HD: i32 = 1 << 3;
const MOD_FL: i32 = 1 << 10;
const MOD_FI: i32 = 1 << 20;
const MOD_SCORE_V2: i32 = 1 << 29;

const DOTNET_UNIX_EPOCH_TICKS: i64 = 621_355_968_000_000_000;
const TICKS_PER_SECOND: i64 = 10_000_000;

#[inline]
fn clamp_hit_f64(count: i16) -> f64 {
    f64::from(i32::from(count.max(0)))
}

#[inline]
fn clamp_hit_i64(count: i16) -> i64 {
    i64::from(count.max(0))
}

#[must_use]
#[allow(clippy::too_many_arguments, clippy::similar_names)]
pub fn calculate_stable_accuracy(
    mode: u8,
    c300: i16,
    c100: i16,
    c50: i16,
    geki: i16,
    katu: i16,
    miss: i16,
    mods: i32,
) -> f64 {
    let n300 = clamp_hit_f64(c300);
    let n100 = clamp_hit_f64(c100);
    let n50 = clamp_hit_f64(c50);
    let ngeki = clamp_hit_f64(geki);
    let nkatu = clamp_hit_f64(katu);
    let nmiss = clamp_hit_f64(miss);

    match mode {
        1 => {
            let total = clamp_hit_i64(c300)
                + clamp_hit_i64(c100)
                + clamp_hit_i64(c50)
                + clamp_hit_i64(miss);
            if total == 0 {
                1.0
            } else {
                let total_f = n300 + n100 + n50 + nmiss;
                (150.0 * n100 + 300.0 * n300) / (300.0 * total_f)
            }
        }
        2 => {
            let total = clamp_hit_i64(c300)
                + clamp_hit_i64(c100)
                + clamp_hit_i64(c50)
                + clamp_hit_i64(katu)
                + clamp_hit_i64(miss);
            if total == 0 {
                1.0
            } else {
                let total_f = n300 + n100 + n50 + nkatu + nmiss;
                (n300 + n100 + n50) / total_f
            }
        }
        3 => {
            let total = clamp_hit_i64(c300)
                + clamp_hit_i64(c100)
                + clamp_hit_i64(c50)
                + clamp_hit_i64(geki)
                + clamp_hit_i64(katu)
                + clamp_hit_i64(miss);
            if total == 0 {
                1.0
            } else {
                let total_f = n300 + n100 + n50 + ngeki + nkatu + nmiss;
                if (mods & MOD_SCORE_V2) != 0 {
                    (50.0 * n50 + 100.0 * n100 + 200.0 * nkatu + 300.0 * n300 + 305.0 * ngeki)
                        / (305.0 * total_f)
                } else {
                    (50.0 * n50 + 100.0 * n100 + 200.0 * nkatu + 300.0 * (n300 + ngeki))
                        / (300.0 * total_f)
                }
            }
        }
        _ => {
            let total = clamp_hit_i64(c300)
                + clamp_hit_i64(c100)
                + clamp_hit_i64(c50)
                + clamp_hit_i64(miss);
            if total == 0 {
                1.0
            } else {
                let total_f = n300 + n100 + n50 + nmiss;
                (50.0 * n50 + 100.0 * n100 + 300.0 * n300) / (300.0 * total_f)
            }
        }
    }
}

#[must_use]
#[allow(clippy::too_many_arguments, clippy::similar_names)]
pub fn calculate_stable_rank(
    mode: u8,
    accuracy: f64,
    c300: i16,
    c100: i16,
    c50: i16,
    geki: i16,
    katu: i16,
    miss: i16,
    mods: i32,
) -> &'static str {
    let silver = (mods & (MOD_HD | MOD_FL)) != 0 || (mode == 3 && (mods & MOD_FI) != 0);
    let x_rank = if silver { "XH" } else { "X" };
    let s_rank = if silver { "SH" } else { "S" };

    match mode {
        2 => {
            let total = clamp_hit_i64(c300)
                + clamp_hit_i64(c100)
                + clamp_hit_i64(c50)
                + clamp_hit_i64(katu)
                + clamp_hit_i64(miss);
            if total == 0 || (accuracy - 1.0).abs() < 1e-9 {
                x_rank
            } else if accuracy > 0.98 {
                s_rank
            } else if accuracy > 0.94 {
                "A"
            } else if accuracy > 0.90 {
                "B"
            } else if accuracy > 0.85 {
                "C"
            } else {
                "D"
            }
        }
        3 => {
            let total = clamp_hit_i64(c300)
                + clamp_hit_i64(c100)
                + clamp_hit_i64(c50)
                + clamp_hit_i64(geki)
                + clamp_hit_i64(katu)
                + clamp_hit_i64(miss);
            if total == 0 || (accuracy - 1.0).abs() < 1e-9 {
                x_rank
            } else if accuracy > 0.95 {
                s_rank
            } else if accuracy > 0.90 {
                "A"
            } else if accuracy > 0.80 {
                "B"
            } else if accuracy > 0.70 {
                "C"
            } else {
                "D"
            }
        }
        _ => {
            let n300 = clamp_hit_i64(c300);
            let n100 = clamp_hit_i64(c100);
            let n50 = clamp_hit_i64(c50);
            let nmiss = clamp_hit_i64(miss);
            let total = n300 + n100 + n50 + nmiss;

            if total == 0 || n300 == total {
                return x_rank;
            }

            let total_f = clamp_hit_f64(c300)
                + clamp_hit_f64(c100)
                + clamp_hit_f64(c50)
                + clamp_hit_f64(miss);
            let r300 = clamp_hit_f64(c300) / total_f;
            let r50 = clamp_hit_f64(c50) / total_f;

            if r300 > 0.9 && r50 <= 0.01 && nmiss == 0 {
                s_rank
            } else if (r300 > 0.8 && nmiss == 0) || r300 > 0.9 {
                "A"
            } else if (r300 > 0.7 && nmiss == 0) || r300 > 0.8 {
                "B"
            } else if r300 > 0.6 {
                "C"
            } else {
                "D"
            }
        }
    }
}

#[must_use]
pub fn ticks_to_rfc3339(date_ticks: i64) -> String {
    if date_ticks <= 0 {
        return String::new();
    }
    let Some(unix_ticks) = date_ticks.checked_sub(DOTNET_UNIX_EPOCH_TICKS) else {
        return String::new();
    };
    let secs = unix_ticks.div_euclid(TICKS_PER_SECOND);
    let rem_ticks = unix_ticks.rem_euclid(TICKS_PER_SECOND);
    let nanos = u32::try_from(rem_ticks.saturating_mul(100)).unwrap_or(0);
    let Some(dt) = DateTime::<Utc>::from_timestamp(secs, nanos) else {
        return String::new();
    };
    if rem_ticks == 0 {
        dt.to_rfc3339_opts(SecondsFormat::Secs, true)
    } else {
        dt.to_rfc3339_opts(SecondsFormat::AutoSi, true)
    }
}

#[must_use]
pub fn iso_date_to_ticks(date: &str) -> i64 {
    let trimmed = date.trim();
    if trimmed.is_empty() {
        return 0;
    }

    let utc_dt = if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
        dt.with_timezone(&Utc)
    } else if let Ok(nd) = NaiveDate::parse_from_str(trimmed, "%Y-%m-%d") {
        let Some(ndt) = nd.and_hms_opt(0, 0, 0) else {
            return 0;
        };
        DateTime::<Utc>::from_naive_utc_and_offset(ndt, Utc)
    } else {
        return 0;
    };

    let secs = utc_dt.timestamp();
    let subsec_ticks = i64::from(utc_dt.timestamp_subsec_nanos() / 100);
    secs.checked_mul(TICKS_PER_SECOND)
        .and_then(|t| DOTNET_UNIX_EPOCH_TICKS.checked_add(t))
        .and_then(|t| t.checked_add(subsec_ticks))
        .unwrap_or(0)
}
