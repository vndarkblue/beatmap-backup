use serde::{Deserialize, Serialize};
use specta::Type;

/// Canonical beatmap status used across the application and UI filters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default, Type)]
#[serde(rename_all = "lowercase")]
pub enum BeatmapStatus {
    Ranked,
    Approved,
    Qualified,
    Loved,
    Pending,
    Graveyard,
    #[default]
    Unranked,
}

impl BeatmapStatus {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ranked => "ranked",
            Self::Approved => "approved",
            Self::Qualified => "qualified",
            Self::Loved => "loved",
            Self::Pending => "pending",
            Self::Graveyard => "graveyard",
            Self::Unranked => "unranked",
        }
    }
}

/// Converts an `osu!.db` (Stable) 1-byte `SubmissionStatus` into canonical `BeatmapStatus`.
///
/// In osu!stable:
/// - 4 = Ranked
/// - 5 = Approved
/// - 6 = Qualified
/// - 7 = Loved
/// - 2 = Pending / WIP
/// - All others (0=Unknown, 1=NotSubmitted, 3=EditableCutoff) = Unranked
#[must_use]
pub const fn status_from_stable_byte(byte: u8) -> BeatmapStatus {
    match byte {
        4 => BeatmapStatus::Ranked,
        5 => BeatmapStatus::Approved,
        6 => BeatmapStatus::Qualified,
        7 => BeatmapStatus::Loved,
        2 => BeatmapStatus::Pending,
        _ => BeatmapStatus::Unranked,
    }
}

/// Returns the exact upstream label used by `osu!.db` for golden fixture verification.
#[must_use]
pub const fn stable_status_label(byte: u8) -> &'static str {
    match byte {
        1 => "NotSubmitted",
        2 => "Pending",
        3 => "EditableCutoff",
        4 => "Ranked",
        5 => "Approved",
        6 => "Qualified",
        7 => "Loved",
        _ => "Unknown",
    }
}

/// Converts an `osu!lazer` `client.realm` `BeatmapOnlineStatus` (`i32`) into canonical `BeatmapStatus`.
///
/// In osu!lazer:
/// - 1 = Ranked
/// - 2 = Approved
/// - 3 = Qualified
/// - 4 = Loved
/// - 0 = Pending
/// - -1 = WIP
/// - -2 = Graveyard
/// - All others (-3=None, -4=LocallyModified) = Unranked
#[must_use]
pub const fn status_from_lazer_int(status: i32) -> BeatmapStatus {
    match status {
        1 => BeatmapStatus::Ranked,
        2 => BeatmapStatus::Approved,
        3 => BeatmapStatus::Qualified,
        4 => BeatmapStatus::Loved,
        0 | -1 => BeatmapStatus::Pending,
        -2 => BeatmapStatus::Graveyard,
        _ => BeatmapStatus::Unranked,
    }
}

/// Returns the exact upstream label used by `osu!lazer` for golden fixture verification.
#[must_use]
pub const fn lazer_status_label(status: i32) -> &'static str {
    match status {
        -4 => "LocallyModified",
        -3 => "None",
        -2 => "Graveyard",
        -1 => "WIP",
        0 => "Pending",
        1 => "Ranked",
        2 => "Approved",
        3 => "Qualified",
        4 => "Loved",
        _ => "None",
    }
}

/// Whether the raw Stable status indicates a locally modified map.
#[must_use]
pub const fn is_locally_modified_stable_byte(byte: u8) -> bool {
    byte == 1
}

/// Whether the raw Lazer status indicates a locally modified map.
#[must_use]
pub const fn is_locally_modified_lazer_int(status: i32) -> bool {
    status == -4
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn test_stable_status_mapping() {
        assert_eq!(status_from_stable_byte(4), BeatmapStatus::Ranked);
        assert_eq!(status_from_stable_byte(5), BeatmapStatus::Approved);
        assert_eq!(status_from_stable_byte(6), BeatmapStatus::Qualified);
        assert_eq!(status_from_stable_byte(7), BeatmapStatus::Loved);
        assert_eq!(status_from_stable_byte(2), BeatmapStatus::Pending);
        assert_eq!(status_from_stable_byte(1), BeatmapStatus::Unranked);
        assert_eq!(status_from_stable_byte(0), BeatmapStatus::Unranked);
    }

    #[test]
    fn test_stable_ranked_vs_lazer_loved_conflation() {
        // Inviolable Rule: Stable 4 is Ranked, while Lazer 4 is Loved.
        assert_eq!(status_from_stable_byte(4), BeatmapStatus::Ranked);
        assert_eq!(status_from_lazer_int(4), BeatmapStatus::Loved);
        assert_ne!(status_from_stable_byte(4), status_from_lazer_int(4));
    }

    #[test]
    fn test_lazer_status_mapping() {
        assert_eq!(status_from_lazer_int(1), BeatmapStatus::Ranked);
        assert_eq!(status_from_lazer_int(2), BeatmapStatus::Approved);
        assert_eq!(status_from_lazer_int(3), BeatmapStatus::Qualified);
        assert_eq!(status_from_lazer_int(4), BeatmapStatus::Loved);
        assert_eq!(status_from_lazer_int(0), BeatmapStatus::Pending);
        assert_eq!(status_from_lazer_int(-1), BeatmapStatus::Pending);
        assert_eq!(status_from_lazer_int(-2), BeatmapStatus::Graveyard);
        assert_eq!(status_from_lazer_int(-3), BeatmapStatus::Unranked);
        assert_eq!(status_from_lazer_int(-4), BeatmapStatus::Unranked);
    }

    #[test]
    fn test_status_labels() {
        assert_eq!(stable_status_label(4), "Ranked");
        assert_eq!(stable_status_label(1), "NotSubmitted");
        assert_eq!(lazer_status_label(-2), "Graveyard");
        assert_eq!(lazer_status_label(1), "Ranked");
        assert_eq!(lazer_status_label(-3), "None");
    }
}
