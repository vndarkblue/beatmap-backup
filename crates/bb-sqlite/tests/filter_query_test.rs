#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::uninlined_format_args,
    clippy::too_many_lines,
    clippy::float_cmp,
    clippy::too_many_arguments
)]

use bb_core::models::beatmap::{BeatmapRecord, BeatmapSetRecord, BeatmapSource, GameMode};
use bb_core::models::filter::{BeatmapFilterQuery, SortDirection, SortField, StatRange};
use bb_core::status::BeatmapStatus;
use bb_sqlite::{
    filter_beatmaps, filter_query_beatmapsets, get_facet_counts, get_filtered_beatmapset_ids,
    get_library_stats, init_database, normalize_text, resolve_missing_collection_maps,
    sync_collection_cache, upsert_beatmapsets,
};
use rusqlite::Connection;

fn create_test_db() -> Connection {
    let conn = Connection::open_in_memory().unwrap();
    init_database(&conn).unwrap();
    conn
}

fn make_dummy_set(
    id: i64,
    title: &str,
    title_unicode: &str,
    artist: &str,
    artist_unicode: &str,
    creator: &str,
    status: BeatmapStatus,
    data_source: BeatmapSource,
) -> BeatmapSetRecord {
    BeatmapSetRecord {
        id,
        title: title.to_string(),
        title_unicode: title_unicode.to_string(),
        artist: artist.to_string(),
        artist_unicode: artist_unicode.to_string(),
        creator: creator.to_string(),
        source: String::new(),
        tags: String::new(),
        status,
        bpm: 120.0,
        folder_name: format!("{id} {artist} - {title}"),
        audio_filename: "audio.mp3".to_string(),
        background_file: "bg.jpg".to_string(),
        preview_time: 40_000,
        has_video: false,
        has_storyboard: false,
        last_updated: "2026-01-01".to_string(),
        added_at: 1_700_000_000,
        data_source,
        lazer_uuid: None,
        search_text: String::new(),
        disk_size_bytes: None,
    }
}

fn make_dummy_map(
    md5: &str,
    id: i64,
    set_id: i64,
    version: &str,
    mode: GameMode,
    stars: f64,
    ar: f64,
    cs: f64,
    status: BeatmapStatus,
    data_source: BeatmapSource,
) -> BeatmapRecord {
    BeatmapRecord {
        md5: md5.to_string(),
        id,
        beatmapset_id: set_id,
        version: version.to_string(),
        mode,
        stars,
        ar,
        cs,
        hp: 5.0,
        od: 8.0,
        bpm: 120.0,
        min_bpm: 120.0,
        max_bpm: 120.0,
        total_length: 120,
        hit_length: 110,
        total_duration_ms: Some(120_000),
        playable_duration_ms: Some(110_000),
        drain_duration_ms: Some(110_000),
        circles: 200,
        sliders: 100,
        spinners: 2,
        max_combo: Some(500),
        osu_filename: format!("Artist - Title [{version}].osu"),
        status,
        played: true,
        last_played: 1_700_000_100,
        highest_grade: Some("S".to_string()),
        data_source,
        is_locally_modified: false,
    }
}

#[test]
fn test_normalize_text_diacritics_and_search() {
    assert_eq!(normalize_text("Tiếng Việt"), "tieng viet");
    assert_eq!(normalize_text("tiếng việt"), "tieng viet");
    assert_eq!(normalize_text("TIẾNG VIỆT"), "tieng viet");
    assert_eq!(normalize_text("Đi Đu Đưa Đi"), "di du dua di");
    assert_eq!(normalize_text("Bích Phương"), "bich phuong");
    assert_eq!(normalize_text("TUYU"), "tuyu");
}

#[test]
fn test_filter_vietnamese_accent_search() {
    let mut conn = create_test_db();

    let set1 = make_dummy_set(
        101,
        "Renai Circulation",
        "恋愛サーキュレーション",
        "Kana Hanazawa",
        "花澤香菜",
        "bakemonogatari",
        BeatmapStatus::Ranked,
        BeatmapSource::OsuDb,
    );
    let map1 = make_dummy_map(
        "md5_1",
        1001,
        101,
        "Hard",
        GameMode::Osu,
        3.5,
        7.0,
        3.5,
        BeatmapStatus::Ranked,
        BeatmapSource::OsuDb,
    );

    let set2 = make_dummy_set(
        102,
        "Di Du Dua Di",
        "Đi Đu Đưa Đi",
        "Bich Phuong",
        "Bích Phương",
        "v-pop creator",
        BeatmapStatus::Ranked,
        BeatmapSource::OsuDb,
    );
    let map2 = make_dummy_map(
        "md5_2",
        1002,
        102,
        "Expert",
        GameMode::Osu,
        6.2,
        9.4,
        4.2,
        BeatmapStatus::Ranked,
        BeatmapSource::OsuDb,
    );

    upsert_beatmapsets(&mut conn, &[set1, set2], &[map1, map2]).unwrap();

    // 1. Searching "bich phuong" finds "Bích Phương"
    let query_viet = BeatmapFilterQuery {
        search: Some("bich phuong".to_string()),
        modes: None,
        statuses: None,
        data_sources: None,
        stars: None,
        ar: None,
        cs: None,
        hp: None,
        od: None,
        bpm: None,
        length: None,
        collections: None,
        played_filter: None,
        has_video: None,
        has_storyboard: None,
        sort_by: None,
        sort_order: None,
        offset: None,
        limit: None,
    };
    let res = filter_query_beatmapsets(&conn, &query_viet).unwrap();
    assert_eq!(res.total, 1);
    assert_eq!(res.items[0].id, 102);
    assert_eq!(res.items[0].artist, "Bich Phuong");

    // 2. Searching with accents "Đi Đu Đưa Đi" finds the same set
    let query_accent = BeatmapFilterQuery {
        search: Some("Đi Đu Đưa Đi".to_string()),
        ..query_viet.clone()
    };
    let res_accent = filter_query_beatmapsets(&conn, &query_accent).unwrap();
    assert_eq!(res_accent.total, 1);
    assert_eq!(res_accent.items[0].id, 102);

    // 3. Multi-token search "Renai Hard" matches set 101
    let query_multi = BeatmapFilterQuery {
        search: Some("Renai Hard".to_string()),
        ..query_viet
    };
    let res_multi = filter_query_beatmapsets(&conn, &query_multi).unwrap();
    assert_eq!(res_multi.total, 1);
    assert_eq!(res_multi.items[0].id, 101);
}

#[test]
fn test_relevance_ranking_order() {
    let mut conn = create_test_db();

    // Set A: exact title "Haru" (+100)
    let set_a = make_dummy_set(
        1,
        "Haru",
        "Haru",
        "Artist A",
        "Artist A",
        "Mapper A",
        BeatmapStatus::Ranked,
        BeatmapSource::OsuDb,
    );
    let map_a = make_dummy_map(
        "md5_a",
        11,
        1,
        "Normal",
        GameMode::Osu,
        3.0,
        6.0,
        3.0,
        BeatmapStatus::Ranked,
        BeatmapSource::OsuDb,
    );

    // Set B: title prefix "Harumachi Clover" (+70)
    let set_b = make_dummy_set(
        2,
        "Harumachi Clover",
        "Harumachi Clover",
        "Artist B",
        "Artist B",
        "Mapper B",
        BeatmapStatus::Ranked,
        BeatmapSource::OsuDb,
    );
    let map_b = make_dummy_map(
        "md5_b",
        12,
        2,
        "Normal",
        GameMode::Osu,
        3.0,
        6.0,
        3.0,
        BeatmapStatus::Ranked,
        BeatmapSource::OsuDb,
    );

    // Set C: creator "Haruto" (+30)
    let set_c = make_dummy_set(
        3,
        "Song C",
        "Song C",
        "Artist C",
        "Artist C",
        "Haruto",
        BeatmapStatus::Ranked,
        BeatmapSource::OsuDb,
    );
    let map_c = make_dummy_map(
        "md5_c",
        13,
        3,
        "Normal",
        GameMode::Osu,
        3.0,
        6.0,
        3.0,
        BeatmapStatus::Ranked,
        BeatmapSource::OsuDb,
    );

    // Set D: tags contains "haru" (+2)
    let mut set_d = make_dummy_set(
        4,
        "Song D",
        "Song D",
        "Artist D",
        "Artist D",
        "Mapper D",
        BeatmapStatus::Ranked,
        BeatmapSource::OsuDb,
    );
    set_d.tags = "haru spring anime".to_string();
    let map_d = make_dummy_map(
        "md5_d",
        14,
        4,
        "Normal",
        GameMode::Osu,
        3.0,
        6.0,
        3.0,
        BeatmapStatus::Ranked,
        BeatmapSource::OsuDb,
    );

    upsert_beatmapsets(
        &mut conn,
        &[set_a, set_b, set_c, set_d],
        &[map_a, map_b, map_c, map_d],
    )
    .unwrap();

    let query = BeatmapFilterQuery {
        search: Some("Haru".to_string()),
        modes: None,
        statuses: None,
        data_sources: None,
        stars: None,
        ar: None,
        cs: None,
        hp: None,
        od: None,
        bpm: None,
        length: None,
        collections: None,
        played_filter: None,
        has_video: None,
        has_storyboard: None,
        sort_by: Some(SortField::Relevance),
        sort_order: Some(SortDirection::Desc),
        offset: None,
        limit: None,
    };

    let res = filter_query_beatmapsets(&conn, &query).unwrap();
    assert_eq!(res.total, 4);

    let ids: Vec<i64> = res.items.iter().map(|item| item.id).collect();
    assert_eq!(
        ids,
        vec![1, 2, 3, 4],
        "Expected relevance order: Set A (+100) > Set B (+70) > Set C (+30) > Set D (+2)"
    );

    // Numeric search exact ID match (+200)
    let query_num = BeatmapFilterQuery {
        search: Some("3".to_string()),
        sort_by: Some(SortField::Relevance),
        ..query
    };
    let res_num = filter_query_beatmapsets(&conn, &query_num).unwrap();
    assert_eq!(res_num.items[0].id, 3);
}

#[test]
fn test_mode_specific_stat_ignore() {
    let mut conn = create_test_db();

    // 1. Mania map with AR = 0.0 (AR is not applicable in Mania)
    let set_mania = make_dummy_set(
        201,
        "Mania Track",
        "Mania Track",
        "Mania Artist",
        "Mania Artist",
        "Mapper M",
        BeatmapStatus::Ranked,
        BeatmapSource::OsuDb,
    );
    let map_mania = make_dummy_map(
        "md5_mania",
        2001,
        201,
        "4K Hyper",
        GameMode::Mania,
        4.5,
        0.0, // AR 0.0
        4.0, // CS 4.0 (Key count)
        BeatmapStatus::Ranked,
        BeatmapSource::OsuDb,
    );

    // 2. Taiko map with CS = 0.0 (CS is not applicable in Taiko)
    let set_taiko = make_dummy_set(
        202,
        "Taiko Track",
        "Taiko Track",
        "Taiko Artist",
        "Taiko Artist",
        "Mapper T",
        BeatmapStatus::Ranked,
        BeatmapSource::OsuDb,
    );
    let map_taiko = make_dummy_map(
        "md5_taiko",
        2002,
        202,
        "Muzukashii",
        GameMode::Taiko,
        3.8,
        8.0,
        0.0, // CS 0.0
        BeatmapStatus::Ranked,
        BeatmapSource::OsuDb,
    );

    upsert_beatmapsets(&mut conn, &[set_mania, set_taiko], &[map_mania, map_taiko]).unwrap();

    // Query with modes = [Mania] and AR range [8.0, 10.0]:
    // Because AR is ignored for Mania, this Mania map MUST match!
    let query_mania = BeatmapFilterQuery {
        search: None,
        modes: Some(vec![GameMode::Mania]),
        statuses: None,
        data_sources: None,
        stars: None,
        ar: Some(StatRange {
            min: Some(8.0),
            max: Some(10.0),
        }),
        cs: None,
        hp: None,
        od: None,
        bpm: None,
        length: None,
        collections: None,
        played_filter: None,
        has_video: None,
        has_storyboard: None,
        sort_by: None,
        sort_order: None,
        offset: None,
        limit: None,
    };

    let res_mania = filter_query_beatmapsets(&conn, &query_mania).unwrap();
    assert_eq!(
        res_mania.total, 1,
        "Mania beatmap should be included because AR is ignored for Mania"
    );
    assert_eq!(res_mania.items[0].id, 201);

    // Query with modes = [Taiko] and CS range [4.0, 6.0]:
    // Because CS is ignored for Taiko, this Taiko map MUST match!
    let query_taiko = BeatmapFilterQuery {
        search: None,
        modes: Some(vec![GameMode::Taiko]),
        statuses: None,
        data_sources: None,
        stars: None,
        ar: None,
        cs: Some(StatRange {
            min: Some(4.0),
            max: Some(6.0),
        }),
        hp: None,
        od: None,
        bpm: None,
        length: None,
        collections: None,
        played_filter: None,
        has_video: None,
        has_storyboard: None,
        sort_by: None,
        sort_order: None,
        offset: None,
        limit: None,
    };

    let res_taiko = filter_query_beatmapsets(&conn, &query_taiko).unwrap();
    assert_eq!(
        res_taiko.total, 1,
        "Taiko beatmap should be included because CS is ignored for Taiko"
    );
    assert_eq!(res_taiko.items[0].id, 202);
}

#[test]
fn test_upsert_source_priority() {
    let mut conn = create_test_db();

    // Step 1: Upsert via osu_db (Priority 3, stars = 5.42, status = Ranked)
    let set_osu = make_dummy_set(
        501,
        "Priority Track",
        "Priority Track",
        "Artist",
        "Artist",
        "Mapper",
        BeatmapStatus::Ranked,
        BeatmapSource::OsuDb,
    );
    let map_osu = make_dummy_map(
        "md5_prio",
        5001,
        501,
        "Insane",
        GameMode::Osu,
        5.42,
        9.0,
        4.0,
        BeatmapStatus::Ranked,
        BeatmapSource::OsuDb,
    );

    upsert_beatmapsets(&mut conn, &[set_osu], &[map_osu]).unwrap();

    // Step 2: Upsert via local_scan (Priority 1, stars = 0.0, status = Unranked)
    let mut set_scan = make_dummy_set(
        501,
        "Priority Track",
        "Priority Track",
        "Artist",
        "Artist",
        "Mapper",
        BeatmapStatus::Unranked,
        BeatmapSource::LocalScan,
    );
    set_scan.bpm = 0.0;
    let mut map_scan = make_dummy_map(
        "md5_prio",
        5001,
        501,
        "Insane",
        GameMode::Osu,
        0.0,
        0.0,
        0.0,
        BeatmapStatus::Unranked,
        BeatmapSource::LocalScan,
    );
    map_scan.bpm = 0.0;

    upsert_beatmapsets(&mut conn, &[set_scan], &[map_scan]).unwrap();

    // Step 3: Query and assert higher priority fields were preserved!
    let query = BeatmapFilterQuery {
        search: Some("Priority Track".to_string()),
        modes: None,
        statuses: None,
        data_sources: None,
        stars: None,
        ar: None,
        cs: None,
        hp: None,
        od: None,
        bpm: None,
        length: None,
        collections: None,
        played_filter: None,
        has_video: None,
        has_storyboard: None,
        sort_by: None,
        sort_order: None,
        offset: None,
        limit: None,
    };

    let res = filter_query_beatmapsets(&conn, &query).unwrap();
    assert_eq!(res.total, 1);
    let set = &res.items[0];
    assert_eq!(
        set.status,
        BeatmapStatus::Ranked,
        "Ranked status should not be overwritten by local_scan"
    );
    assert_eq!(
        set.data_source,
        BeatmapSource::OsuDb,
        "data_source should remain osu_db"
    );

    let map = &set.beatmaps[0];
    assert_eq!(
        map.stars, 5.42,
        "Star rating 5.42 should not be overwritten by 0.0 from local_scan"
    );
    assert_eq!(map.status, BeatmapStatus::Ranked);
}

#[test]
fn test_collection_cache_and_missing_maps() {
    let mut conn = create_test_db();

    let set = make_dummy_set(
        601,
        "Col Track",
        "Col Track",
        "Artist",
        "Artist",
        "Mapper",
        BeatmapStatus::Ranked,
        BeatmapSource::OsuDb,
    );
    let map = make_dummy_map(
        "md5_present",
        6001,
        601,
        "Insane",
        GameMode::Osu,
        4.0,
        8.0,
        4.0,
        BeatmapStatus::Ranked,
        BeatmapSource::OsuDb,
    );

    upsert_beatmapsets(&mut conn, &[set], &[map]).unwrap();

    // Sync collection cache with 1 installed map and 1 missing map
    let col_md5s = vec!["md5_present".to_string(), "md5_missing".to_string()];
    sync_collection_cache(&mut conn, "Stream Collection", "stable", &col_md5s).unwrap();

    // 1. Filter by collection "Stream Collection"
    let query = BeatmapFilterQuery {
        search: None,
        modes: None,
        statuses: None,
        data_sources: None,
        stars: None,
        ar: None,
        cs: None,
        hp: None,
        od: None,
        bpm: None,
        length: None,
        collections: Some(vec!["Stream Collection".to_string()]),
        played_filter: None,
        has_video: None,
        has_storyboard: None,
        sort_by: None,
        sort_order: None,
        offset: None,
        limit: None,
    };
    let res = filter_query_beatmapsets(&conn, &query).unwrap();
    assert_eq!(res.total, 1);
    assert_eq!(res.items[0].id, 601);

    // 2. Resolve missing maps
    let missing = resolve_missing_collection_maps(&conn, "Stream Collection", "stable").unwrap();
    assert_eq!(missing, vec!["md5_missing".to_string()]);

    // 3. Facet counts & Library stats
    let facets = get_facet_counts(&conn).unwrap();
    assert_eq!(facets.total, 1);
    assert_eq!(facets.ranked, 1);
    assert_eq!(facets.osu, 1);

    let lib_stats = get_library_stats(&conn).unwrap();
    assert_eq!(lib_stats.total_beatmapsets, 1);
    assert_eq!(lib_stats.total_beatmaps, 1);
    assert_eq!(lib_stats.total_collections, 1);

    let ids = get_filtered_beatmapset_ids(&conn, &query).unwrap();
    assert_eq!(ids, vec![601]);
}

#[test]
fn test_filter_beatmaps_exact_difficulty_pagination() {
    let mut conn = create_test_db();

    // Insert 2 sets: Set 1 has 3 difficulties, Set 2 has 2 difficulties (Total: 5 beatmaps, 2 sets)
    let set1 = make_dummy_set(
        1001,
        "Song One",
        "Song One Uni",
        "Artist A",
        "Artist A Uni",
        "Mapper 1",
        BeatmapStatus::Ranked,
        BeatmapSource::OsuDb,
    );
    let mut map1_easy = make_dummy_map(
        "md5_1_easy",
        10011,
        1001,
        "Easy",
        GameMode::Osu,
        1.5,
        3.0,
        3.0,
        BeatmapStatus::Ranked,
        BeatmapSource::OsuDb,
    );
    map1_easy.bpm = 120.0;
    let mut map1_norm = make_dummy_map(
        "md5_1_norm",
        10012,
        1001,
        "Normal",
        GameMode::Osu,
        2.5,
        5.0,
        4.0,
        BeatmapStatus::Ranked,
        BeatmapSource::OsuDb,
    );
    map1_norm.bpm = 120.0;
    let mut map1_hard = make_dummy_map(
        "md5_1_hard",
        10013,
        1001,
        "Hard",
        GameMode::Osu,
        3.8,
        7.0,
        4.0,
        BeatmapStatus::Ranked,
        BeatmapSource::OsuDb,
    );
    map1_hard.bpm = 120.0;

    let set2 = make_dummy_set(
        1002,
        "Song Two",
        "Song Two Uni",
        "Artist B",
        "Artist B Uni",
        "Mapper 2",
        BeatmapStatus::Ranked,
        BeatmapSource::OsuDb,
    );
    let mut map2_insane = make_dummy_map(
        "md5_2_insane",
        10021,
        1002,
        "Insane",
        GameMode::Osu,
        4.8,
        8.5,
        4.0,
        BeatmapStatus::Ranked,
        BeatmapSource::OsuDb,
    );
    map2_insane.bpm = 180.0;
    let mut map2_extra = make_dummy_map(
        "md5_2_extra",
        10022,
        1002,
        "Extra",
        GameMode::Osu,
        5.8,
        9.2,
        4.2,
        BeatmapStatus::Ranked,
        BeatmapSource::OsuDb,
    );
    map2_extra.bpm = 180.0;

    upsert_beatmapsets(
        &mut conn,
        &[set1, set2],
        &[map1_easy, map1_norm, map1_hard, map2_insane, map2_extra],
    )
    .unwrap();

    // Query with limit 2 (pageSize = 2), offset 0 (page = 1)
    let query_p1 = BeatmapFilterQuery {
        search: None,
        modes: None,
        statuses: None,
        data_sources: None,
        stars: None,
        ar: None,
        cs: None,
        hp: None,
        od: None,
        bpm: None,
        length: None,
        collections: None,
        played_filter: None,
        has_video: None,
        has_storyboard: None,
        sort_by: Some(SortField::Stars),
        sort_order: Some(SortDirection::Asc),
        offset: Some(0),
        limit: Some(2),
    };

    let p1 = filter_beatmaps(&conn, &query_p1).unwrap();
    assert_eq!(p1.total_beatmaps, 5, "Total beatmaps must be exactly 5");
    assert_eq!(
        p1.total_beatmapsets, 2,
        "Total beatmapsets must be exactly 2"
    );
    assert_eq!(p1.items.len(), 2, "Page 1 must contain exactly 2 beatmaps");
    assert_eq!(p1.items[0].version, "Easy");
    assert_eq!(p1.items[1].version, "Normal");
    assert!(p1.has_more, "Page 1 should have more items");

    // Page 2: offset 2, limit 2
    let query_p2 = BeatmapFilterQuery {
        offset: Some(2),
        ..query_p1.clone()
    };
    let p2 = filter_beatmaps(&conn, &query_p2).unwrap();
    assert_eq!(p2.items.len(), 2, "Page 2 must contain exactly 2 beatmaps");
    assert_eq!(p2.items[0].version, "Hard");
    assert_eq!(p2.items[1].version, "Insane");
    assert!(p2.has_more, "Page 2 should have more items");

    // Page 3: offset 4, limit 2
    let query_p3 = BeatmapFilterQuery {
        offset: Some(4),
        ..query_p1
    };
    let p3 = filter_beatmaps(&conn, &query_p3).unwrap();
    assert_eq!(p3.items.len(), 1, "Page 3 must contain remaining 1 beatmap");
    assert_eq!(p3.items[0].version, "Extra");
    assert!(!p3.has_more, "Page 3 should not have more items");
}

#[test]
fn test_data_source_filtering_with_lazer_uuid() {
    let mut conn = create_test_db();

    // Set 1: Exists in Stable only (osu_db)
    let s1 = make_dummy_set(
        101,
        "Stable Only",
        "Stable Only",
        "Artist",
        "Artist",
        "Mapper",
        BeatmapStatus::Ranked,
        BeatmapSource::OsuDb,
    );
    let m1 = make_dummy_map(
        "md5_1",
        1001,
        101,
        "Hard",
        GameMode::Osu,
        4.0,
        8.0,
        4.0,
        BeatmapStatus::Ranked,
        BeatmapSource::OsuDb,
    );

    // Set 2: Exists in Stable AND Lazer (osu_db, but with lazer_uuid linked)
    let mut s2 = make_dummy_set(
        102,
        "Shared Map",
        "Shared Map",
        "Artist",
        "Artist",
        "Mapper",
        BeatmapStatus::Ranked,
        BeatmapSource::OsuDb,
    );
    s2.lazer_uuid = Some("lazer-uuid-102".to_string());
    let m2 = make_dummy_map(
        "md5_2",
        1002,
        102,
        "Insane",
        GameMode::Osu,
        5.0,
        9.0,
        4.0,
        BeatmapStatus::Ranked,
        BeatmapSource::OsuDb,
    );

    // Set 3: Exists in Lazer only (lazer_db)
    let mut s3 = make_dummy_set(
        103,
        "Lazer Only",
        "Lazer Only",
        "Artist",
        "Artist",
        "Mapper",
        BeatmapStatus::Ranked,
        BeatmapSource::LazerDb,
    );
    s3.lazer_uuid = Some("lazer-uuid-103".to_string());
    let m3 = make_dummy_map(
        "md5_3",
        1003,
        103,
        "Expert",
        GameMode::Osu,
        6.0,
        9.5,
        4.0,
        BeatmapStatus::Ranked,
        BeatmapSource::LazerDb,
    );

    upsert_beatmapsets(&mut conn, &[s1, s2, s3], &[m1, m2, m3]).unwrap();

    let base_query = BeatmapFilterQuery {
        modes: None,
        statuses: None,
        stars: None,
        bpm: None,
        length: None,
        ar: None,
        cs: None,
        hp: None,
        od: None,
        collections: None,
        data_sources: None,
        search: None,
        played_filter: None,
        has_video: None,
        has_storyboard: None,
        sort_by: None,
        sort_order: None,
        offset: Some(0),
        limit: Some(50),
    };

    // 1. Filter Stable only: should return s1 and s2 (total 2 sets, 2 beatmaps)
    let q_stable = BeatmapFilterQuery {
        data_sources: Some(vec![BeatmapSource::OsuDb, BeatmapSource::LocalScan]),
        ..base_query.clone()
    };
    let res_stable = filter_beatmaps(&conn, &q_stable).unwrap();
    assert_eq!(res_stable.total_beatmaps, 2);
    assert_eq!(res_stable.total_beatmapsets, 2);
    let md5s: Vec<_> = res_stable.items.iter().map(|b| b.md5.as_str()).collect();
    assert!(md5s.contains(&"md5_1"));
    assert!(md5s.contains(&"md5_2"));
    assert!(!md5s.contains(&"md5_3"));

    // 2. Filter Lazer only: should return s2 (via lazer_uuid) and s3 (total 2 sets, 2 beatmaps)
    let q_lazer = BeatmapFilterQuery {
        data_sources: Some(vec![BeatmapSource::LazerDb]),
        ..base_query.clone()
    };
    let res_lazer = filter_beatmaps(&conn, &q_lazer).unwrap();
    assert_eq!(res_lazer.total_beatmaps, 2);
    assert_eq!(res_lazer.total_beatmapsets, 2);
    let md5s_lazer: Vec<_> = res_lazer.items.iter().map(|b| b.md5.as_str()).collect();
    assert!(!md5s_lazer.contains(&"md5_1"));
    assert!(md5s_lazer.contains(&"md5_2"));
    assert!(md5s_lazer.contains(&"md5_3"));

    // 3. Filter Both: should return all 3 sets (total 3 sets, 3 beatmaps)
    let q_both = BeatmapFilterQuery {
        data_sources: Some(vec![
            BeatmapSource::OsuDb,
            BeatmapSource::LocalScan,
            BeatmapSource::LazerDb,
        ]),
        ..base_query.clone()
    };
    let res_both = filter_beatmaps(&conn, &q_both).unwrap();
    assert_eq!(res_both.total_beatmaps, 3);
    assert_eq!(res_both.total_beatmapsets, 3);

    // 4. Filter Empty sources: should return 0
    let q_empty = BeatmapFilterQuery {
        data_sources: Some(vec![]),
        ..base_query
    };
    let res_empty = filter_beatmaps(&conn, &q_empty).unwrap();
    assert_eq!(res_empty.total_beatmaps, 0);
    assert_eq!(res_empty.total_beatmapsets, 0);
}
