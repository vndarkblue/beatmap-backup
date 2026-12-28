using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text.Json;
using System.Text.RegularExpressions;
using Realms;
using Realms.Exceptions;
using LazerRealmReader;

public static class RealmOpener
{
    private static readonly Regex SchemaVersionRegex = new Regex(
        @"(?:last|previously)\s*set version\s*\(?(\d+)\)?",
        RegexOptions.IgnoreCase | RegexOptions.Compiled
    );

    private static readonly Type[] ReaderSchema = new[]
    {
        typeof(BeatmapSetInfo),
        typeof(BeatmapInfo),
        typeof(BeatmapDifficulty),
        typeof(BeatmapMetadata),
        typeof(RealmUser),
        typeof(RulesetInfo),
        typeof(RealmNamedFileUsage),
        typeof(RealmFile),
        typeof(BeatmapUserSettings),
        typeof(BeatmapCollection),
        typeof(SkinInfo),
        typeof(ScoreInfo)
    };

    public static Realm OpenReadOnly(string realmPath, ulong? explicitSchemaVersion = null)
    {
        if (explicitSchemaVersion.HasValue)
        {
            var explicitConfig = new RealmConfiguration(realmPath)
            {
                IsReadOnly = true,
                SchemaVersion = explicitSchemaVersion.Value,
                Schema = ReaderSchema
            };
            return Realm.GetInstance(explicitConfig);
        }

        // Pass 1: Probe with SchemaVersion = 0
        var probeConfig = new RealmConfiguration(realmPath)
        {
            IsReadOnly = true,
            SchemaVersion = 0,
            Schema = ReaderSchema
        };

        try
        {
            return Realm.GetInstance(probeConfig);
        }
        catch (Exception ex)
        {
            string err = ex.Message + " " + (ex.InnerException?.Message ?? "");
            var match = SchemaVersionRegex.Match(err);
            if (match.Success && ulong.TryParse(match.Groups[1].Value, out ulong diskVersion))
            {
                // Pass 2: Open with the exact schema version present on disk
                var versionedConfig = new RealmConfiguration(realmPath)
                {
                    IsReadOnly = true,
                    SchemaVersion = diskVersion,
                    Schema = ReaderSchema
                };
                return Realm.GetInstance(versionedConfig);
            }

            throw;
        }
    }
}

class Program
{
    static int Main(string[] args)
    {
        if (args.Length == 0)
        {
            Console.Error.WriteLine("Usage: lazer-realm-reader <realm-path> [--mode <all|beatmaps|collections|skins|scores>] [--filter-md5s <md5,md5,...>] [--filter-md5s-stdin]");
            return 1;
        }

        string realmPath = args[0];
        string mode = "all";
        HashSet<string>? filterMd5s = null;

        for (int i = 1; i < args.Length; i++)
        {
            if (args[i] == "--mode" && i + 1 < args.Length)
            {
                mode = args[++i].ToLowerInvariant();
            }
            else if (args[i] == "--filter-md5s-stdin")
            {
                string stdinText = Console.In.ReadToEnd();
                var md5List = stdinText.Split(new[] { ',', ';', '\r', '\n', ' ', '\t' }, StringSplitOptions.RemoveEmptyEntries);
                filterMd5s = new HashSet<string>(md5List.Select(m => m.Trim().ToLowerInvariant()), StringComparer.OrdinalIgnoreCase);
            }
            else if (args[i] == "--filter-md5s" && i + 1 < args.Length)
            {
                var md5List = args[++i].Split(new[] { ',', ';' }, StringSplitOptions.RemoveEmptyEntries);
                filterMd5s = new HashSet<string>(md5List.Select(m => m.Trim().ToLowerInvariant()), StringComparer.OrdinalIgnoreCase);
            }
        }

        if (!File.Exists(realmPath))
        {
            Console.Error.WriteLine($"Realm file not found: {realmPath}");
            return 1;
        }

        Realm realm;
        try
        {
            realm = RealmOpener.OpenReadOnly(realmPath);
        }
        catch (Exception ex)
        {
            Console.Error.WriteLine($"Failed to open realm: {ex.Message}");
            return 2;
        }

        using (realm)
        {
            try
            {
                using var stdout = Console.OpenStandardOutput();
                using var writer = new Utf8JsonWriter(stdout, new JsonWriterOptions { Indented = false });

                writer.WriteStartObject();

                if (mode == "all" || mode == "beatmaps")
                {
                    writer.WritePropertyName("beatmap_sets");
                    writer.WriteStartArray();

                    var sets = realm.All<BeatmapSetInfo>().Where(s => !s.DeletePending);
                    foreach (var s in sets)
                    {
                        // If filterMd5s is set, check if any beatmap in this set matches
                        if (filterMd5s != null && !s.Beatmaps.Any(b => filterMd5s.Contains(b.MD5Hash?.ToLowerInvariant() ?? "") || (!string.IsNullOrEmpty(b.OnlineMD5Hash) && filterMd5s.Contains(b.OnlineMD5Hash.ToLowerInvariant()))))
                        {
                            continue;
                        }

                        writer.WriteStartObject();
                        writer.WriteString("id", s.ID.ToString());
                        writer.WriteNumber("online_id", s.OnlineID);
                        writer.WriteString("date_added", s.DateAdded.ToString("o"));
                        if (s.DateSubmitted.HasValue)
                            writer.WriteString("date_submitted", s.DateSubmitted.Value.ToString("o"));
                        else
                            writer.WriteNull("date_submitted");
                        if (s.DateRanked.HasValue)
                            writer.WriteString("date_ranked", s.DateRanked.Value.ToString("o"));
                        else
                            writer.WriteNull("date_ranked");

                        writer.WriteNumber("status", s.StatusInt);
                        writer.WriteBoolean("delete_pending", s.DeletePending);
                        writer.WriteString("hash", s.Hash ?? "");
                        writer.WriteBoolean("protected", s.Protected);

                        // Files
                        writer.WritePropertyName("files");
                        writer.WriteStartArray();
                        foreach (var f in s.Files)
                        {
                            writer.WriteStartObject();
                            writer.WriteString("filename", f.Filename ?? "");
                            writer.WriteString("file_hash", f.File?.Hash ?? "");
                            writer.WriteEndObject();
                        }
                        writer.WriteEndArray();

                        // Beatmaps
                        writer.WritePropertyName("beatmaps");
                        writer.WriteStartArray();
                        foreach (var b in s.Beatmaps)
                        {
                            if (filterMd5s != null && !filterMd5s.Contains(b.MD5Hash?.ToLowerInvariant() ?? "") && (string.IsNullOrEmpty(b.OnlineMD5Hash) || !filterMd5s.Contains(b.OnlineMD5Hash.ToLowerInvariant())))
                            {
                                continue;
                            }

                            writer.WriteStartObject();
                            writer.WriteString("id", b.ID.ToString());
                            writer.WriteNumber("beatmap_set_id", s.OnlineID);
                            writer.WriteString("difficulty_name", b.DifficultyName ?? "");
                            writer.WriteNumber("ruleset_id", b.Ruleset?.OnlineID ?? 0);
                            writer.WriteString("ruleset_short_name", b.Ruleset?.ShortName ?? "osu");

                            var diff = b.Difficulty;
                            writer.WriteNumber("drain_rate", diff?.DrainRate ?? 5f);
                            writer.WriteNumber("circle_size", diff?.CircleSize ?? 5f);
                            writer.WriteNumber("overall_difficulty", diff?.OverallDifficulty ?? 5f);
                            writer.WriteNumber("approach_rate", diff?.ApproachRate ?? 5f);
                            writer.WriteNumber("slider_multiplier", diff?.SliderMultiplier ?? 1.4);
                            writer.WriteNumber("slider_tick_rate", diff?.SliderTickRate ?? 1.0);

                            var meta = b.Metadata;
                            writer.WriteString("title", meta?.Title ?? "");
                            writer.WriteString("title_unicode", meta?.TitleUnicode ?? "");
                            writer.WriteString("artist", meta?.Artist ?? "");
                            writer.WriteString("artist_unicode", meta?.ArtistUnicode ?? "");
                            writer.WriteString("creator", meta?.Author?.Username ?? "");
                            writer.WriteNumber("creator_id", meta?.Author?.OnlineID ?? 0);
                            writer.WriteString("source", meta?.Source ?? "");
                            writer.WriteString("tags", meta?.Tags ?? "");
                            writer.WriteNumber("preview_time", meta?.PreviewTime ?? -1);
                            writer.WriteString("audio_file", meta?.AudioFile ?? "");
                            writer.WriteString("background_file", meta?.BackgroundFile ?? "");

                            writer.WriteNumber("status", b.StatusInt);
                            writer.WriteNumber("online_id", b.OnlineID);
                            writer.WriteNumber("length", b.Length);
                            writer.WriteNumber("bpm", b.BPM);
                            writer.WriteString("hash", b.Hash ?? "");
                            writer.WriteNumber("star_rating", b.StarRating);
                            writer.WriteString("md5", b.MD5Hash ?? "");
                            writer.WriteString("online_md5", b.OnlineMD5Hash ?? "");

                            if (b.LastLocalUpdate.HasValue)
                                writer.WriteString("last_local_update", b.LastLocalUpdate.Value.ToString("o"));
                            else
                                writer.WriteNull("last_local_update");

                            if (b.LastOnlineUpdate.HasValue)
                                writer.WriteString("last_online_update", b.LastOnlineUpdate.Value.ToString("o"));
                            else
                                writer.WriteNull("last_online_update");

                            writer.WriteBoolean("hidden", b.Hidden);
                            writer.WriteNumber("end_time_object_count", b.EndTimeObjectCount);
                            writer.WriteNumber("total_object_count", b.TotalObjectCount);

                            if (b.LastPlayed.HasValue)
                                writer.WriteString("last_played", b.LastPlayed.Value.ToString("o"));
                            else
                                writer.WriteNull("last_played");

                            writer.WriteNumber("beat_divisor", b.BeatDivisor);
                            if (b.EditorTimestamp.HasValue)
                                writer.WriteNumber("editor_timestamp", b.EditorTimestamp.Value);
                            else
                                writer.WriteNull("editor_timestamp");

                            writer.WriteNumber("audio_offset", b.UserSettings?.Offset ?? 0.0);

                            writer.WriteEndObject();
                        }
                        writer.WriteEndArray();

                        writer.WriteEndObject();
                    }
                    writer.WriteEndArray();
                }

                if (mode == "all" || mode == "collections")
                {
                    writer.WritePropertyName("collections");
                    writer.WriteStartArray();
                    var collections = realm.All<BeatmapCollection>();
                    foreach (var c in collections)
                    {
                        writer.WriteStartObject();
                        writer.WriteString("id", c.ID.ToString());
                        writer.WriteString("name", c.Name ?? "");
                        writer.WriteString("last_modified", c.LastModified.ToString("o"));
                        writer.WritePropertyName("beatmap_md5_hashes");
                        writer.WriteStartArray();
                        foreach (var md5 in c.BeatmapMD5Hashes)
                        {
                            writer.WriteStringValue(md5.ToLowerInvariant());
                        }
                        writer.WriteEndArray();
                        writer.WriteEndObject();
                    }
                    writer.WriteEndArray();
                }

                if (mode == "all" || mode == "skins")
                {
                    writer.WritePropertyName("skins");
                    writer.WriteStartArray();
                    var skins = realm.All<SkinInfo>();
                    foreach (var s in skins)
                    {
                        writer.WriteStartObject();
                        writer.WriteString("id", s.ID.ToString());
                        writer.WriteString("name", s.Name ?? "");
                        writer.WriteString("creator", s.Creator ?? "");
                        writer.WriteString("instantiation_info", s.InstantiationInfo ?? "");
                        writer.WriteString("hash", s.Hash ?? "");
                        writer.WriteBoolean("protected", s.Protected);
                        writer.WriteBoolean("delete_pending", s.DeletePending);

                        writer.WritePropertyName("files");
                        writer.WriteStartArray();
                        foreach (var f in s.Files)
                        {
                            writer.WriteStartObject();
                            writer.WriteString("filename", f.Filename ?? "");
                            writer.WriteString("file_hash", f.File?.Hash ?? "");
                            writer.WriteEndObject();
                        }
                        writer.WriteEndArray();

                        writer.WriteEndObject();
                    }
                    writer.WriteEndArray();
                }

                if (mode == "all" || mode == "scores")
                {
                    writer.WritePropertyName("scores");
                    writer.WriteStartArray();
                    var scores = realm.All<ScoreInfo>();
                    foreach (var s in scores)
                    {
                        writer.WriteStartObject();
                        writer.WriteString("id", s.ID.ToString());
                        writer.WriteNumber("online_id", s.OnlineID);
                        writer.WriteNumber("legacy_online_id", s.LegacyOnlineID);
                        writer.WriteString("beatmap_md5", s.BeatmapInfo?.MD5Hash ?? "");
                        writer.WriteNumber("beatmap_online_id", s.BeatmapInfo?.OnlineID ?? -1);
                        writer.WriteNumber("beatmap_set_id", s.BeatmapInfo?.BeatmapSet?.OnlineID ?? -1);
                        writer.WriteString("beatmap_set_uuid", s.BeatmapInfo?.BeatmapSet?.ID.ToString() ?? "");
                        writer.WriteString("beatmap_hash", s.BeatmapHash ?? "");
                        writer.WriteNumber("ruleset_id", s.Ruleset?.OnlineID ?? 0);
                        writer.WriteString("ruleset_short_name", s.Ruleset?.ShortName ?? "osu");
                        writer.WriteString("user_name", s.RealmUser?.Username ?? "");
                        writer.WriteNumber("user_online_id", s.RealmUser?.OnlineID ?? 1);
                        writer.WriteNumber("total_score", s.TotalScore);
                        writer.WriteNumber("max_combo", s.MaxCombo);
                        writer.WriteNumber("accuracy", s.Accuracy);
                        writer.WriteString("rank", ScoreRankHelper.FormatRank(s.RankInt));
                        writer.WriteNumber("rank_int", s.RankInt);
                        writer.WriteString("date", s.Date.ToString("o"));
                        if (s.PP.HasValue)
                            writer.WriteNumber("pp", s.PP.Value);
                        else
                            writer.WriteNull("pp");
                        writer.WriteString("mods_json", s.ModsJson ?? "");
                        writer.WriteString("hash", s.Hash ?? "");
                        writer.WriteBoolean("delete_pending", s.DeletePending);

                        writer.WritePropertyName("files");
                        writer.WriteStartArray();
                        foreach (var f in s.Files)
                        {
                            writer.WriteStartObject();
                            writer.WriteString("filename", f.Filename ?? "");
                            writer.WriteString("file_hash", f.File?.Hash ?? "");
                            writer.WriteEndObject();
                        }
                        writer.WriteEndArray();

                        writer.WriteEndObject();
                    }
                    writer.WriteEndArray();
                }

                writer.WriteEndObject();
                writer.Flush();
            }
            catch (Exception ex)
            {
                Console.Error.WriteLine($"Error processing realm: {ex.Message}\n{ex.StackTrace}");
                return 3;
            }
        }

        return 0;
    }
}
