#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::unreadable_literal,
    clippy::type_complexity
)]
use bb_core::models::{backup::ClientSourceType, score::ScoreRecord};
use bb_sqlite::{
    init_database,
    scores_repo::{query_replay_dependencies_for_backup, replace_scores_by_source},
};
use rusqlite::Connection;
use serde_json::json;

fn database() -> Connection {
    let c = Connection::open_in_memory().unwrap();
    init_database(&c).unwrap();
    c
}

fn column(c: &Connection, table: &str, name: &str) -> bool {
    c.query_row(
        "SELECT count(*) FROM pragma_table_info(?1) WHERE name=?2",
        [table, name],
        |r| r.get::<_, i64>(0),
    )
    .unwrap()
        == 1
}

fn score(id: &str, source: &str) -> ScoreRecord {
    serde_json::from_value(json!({
        "id":id,"beatmapMd5":"abc","beatmapOnlineId":1,"beatmapSetId":2,
        "rulesetId":0,"playerName":"p","totalScore":100,"maxCombo":2,
        "accuracy":1.0,"rank":"X","date":"2026-01-01","dateTicks":638712864000000000_i64,
        "mods":0,"modsJson":null,"replayHash":"","hasReplayFile":false,
        "replayFilePath":null,"isLazerScore":source=="lazer","source":source,
        "c300":100,"c100":2,"c50":1,"geki":10,"katu":3,"miss":1,"perfect":false,
        "onlineScoreId":987,"additionalMods":0.5,"scoreVersion":20240101,"hpGraph":"graph"
    }))
    .unwrap()
}

#[test]
fn tc04_migration_from_v6_and_v7_upgrades_to_v8_backfills_scores_and_preserves_tables() {
    for version in ["4", "5", "6", "7"] {
        let c = database();
        if version == "6" || version == "7" {
            c.execute_batch("INSERT INTO scores(id,beatmap_md5,beatmap_online_id,beatmap_set_id,ruleset_id,player_name,total_score,max_combo,accuracy,rank,date,mods,replay_hash,is_lazer_score) VALUES ('s','a',1,1,0,'p',1,1,1,'X','d',0,'',0),('l','b',2,2,0,'p',1,1,1,'X','d',0,'',1);").unwrap();
        }
        c.execute(
            "UPDATE meta SET value=?1 WHERE key='schema_version'",
            [version],
        )
        .unwrap();
        if version == "4" || version == "5" {
            c.execute_batch("DROP TABLE scores;").unwrap();
        }
        c.execute(
            "INSERT OR REPLACE INTO meta VALUES ('stable_synced_mtime_ms','1')",
            [],
        )
        .unwrap();
        init_database(&c).unwrap();
        let v: String = c
            .query_row(
                "SELECT value FROM meta WHERE key='schema_version'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(v, "8");
        assert!(column(&c, "beatmaps", "is_locally_modified"));
        for name in [
            "source_client",
            "date_ticks",
            "c300",
            "c100",
            "c50",
            "geki",
            "katu",
            "miss",
            "perfect",
            "online_score_id",
            "additional_mods",
            "score_version",
            "hp_graph",
        ] {
            assert!(column(&c, "scores", name), "{name}");
        }
        let n: i64 = c
            .query_row(
                "SELECT count(*) FROM meta WHERE key='stable_synced_mtime_ms'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 0);
        if version == "6" || version == "7" {
            let sources: Vec<String> = c
                .prepare("SELECT source_client FROM scores ORDER BY id")
                .unwrap()
                .query_map([], |r| r.get(0))
                .unwrap()
                .map(Result::unwrap)
                .collect();
            assert_eq!(sources, ["lazer", "stable"]);
        }
    }
}

#[test]
fn tc05_reopening_v8_is_noop_and_failed_migration_rolls_back_savepoint() {
    let c = database();
    init_database(&c).unwrap();
    c.execute_batch("UPDATE meta SET value='7' WHERE key='schema_version'; CREATE TRIGGER fail_v8 BEFORE UPDATE ON meta WHEN NEW.key='schema_version' AND NEW.value='8' BEGIN SELECT RAISE(ABORT,'fail'); END;").unwrap();
    assert!(init_database(&c).is_err());
    let v: String = c
        .query_row(
            "SELECT value FROM meta WHERE key='schema_version'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(v, "7");
}

#[test]
fn tc06_replace_scores_by_source_is_atomic_prunes_zombies_and_rolls_back_on_error() {
    let mut c = database();
    replace_scores_by_source(
        &mut c,
        ClientSourceType::Stable,
        &[score("s1", "stable"), score("s2", "stable")],
    )
    .unwrap();
    replace_scores_by_source(&mut c, ClientSourceType::Lazer, &[score("l1", "lazer")]).unwrap();
    replace_scores_by_source(&mut c, ClientSourceType::Stable, &[score("s1", "stable")]).unwrap();
    c.execute_batch(
        "CREATE TRIGGER fail_insert BEFORE INSERT ON scores BEGIN SELECT RAISE(ABORT,'fail'); END;",
    )
    .unwrap();
    assert!(
        replace_scores_by_source(&mut c, ClientSourceType::Stable, &[score("s3", "stable")])
            .is_err()
    );
    let ids: Vec<String> = c
        .prepare("SELECT id FROM scores ORDER BY id")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(ids, ["l1", "s1"]);
    let lossless: (i64, i64, i64, i64, i64, i64, i64, i64, Option<f64>, Option<i64>, Option<String>) = c
        .query_row(
            "SELECT c300, c100, c50, geki, katu, miss, date_ticks, online_score_id, additional_mods, score_version, hp_graph FROM scores WHERE id='s1'",
            [],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                    r.get(7)?,
                    r.get(8)?,
                    r.get(9)?,
                    r.get(10)?,
                ))
            },
        )
        .unwrap();
    assert_eq!(
        lossless,
        (
            100,
            2,
            1,
            10,
            3,
            1,
            638712864000000000,
            987,
            Some(0.5),
            Some(20240101),
            Some("graph".into())
        )
    );
}

#[test]
fn tc07_view_replay_dependencies_handles_is_locally_modified_zero_set_id_and_48bit_i64() {
    let c = database();
    c.execute_batch("INSERT INTO beatmapsets(id,title,artist,creator,status,folder_name) VALUES (100,'a','a','a','unranked','a'),(200,'b','b','b','ranked','b'),(-4000000000,'c','c','c','unranked','c');").unwrap();
    c.execute_batch("INSERT INTO beatmaps(md5,id,beatmapset_id,version,status) VALUES ('a',1,100,'a','unranked'),('b',2,200,'b','ranked'),('c',0,-4000000000,'c','unranked');").unwrap();
    c.execute(
        "UPDATE beatmaps SET is_locally_modified=1 WHERE md5='a'",
        [],
    )
    .unwrap();
    c.execute_batch("INSERT INTO scores(id,beatmap_md5,beatmap_online_id,beatmap_set_id,ruleset_id,player_name,total_score,max_combo,accuracy,rank,date,mods,replay_hash,is_lazer_score,source_client) VALUES ('a','a',1,100,0,'p',1,1,1,'X','d',0,'',0,'stable'),('b','b',2,0,0,'p',1,1,1,'X','d',0,'',0,'stable'),('c','c',0,-4000000000,0,'p',1,1,1,'X','d',0,'',0,'stable');").unwrap();
    let rows = query_replay_dependencies_for_backup(
        &c,
        ClientSourceType::Stable,
        Some(&[-4000000000]),
        false,
    )
    .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].local_set_id, Some(-4000000000_i64));
    let reasons: Vec<(String, String)> = c
        .prepare("SELECT beatmap_md5,pin_reason FROM view_replay_dependencies ORDER BY beatmap_md5")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(
        reasons,
        [
            ("a".into(), "locally_edited".into()),
            ("b".into(), "clean_online".into()),
            ("c".into(), "locally_edited".into())
        ]
    );
}
