use super::{Telemetry, discovery::Source, reader::MAX_LINE};
use serde_json::json;
use std::{
    fs::{self, File},
    io::Write,
    path::Path,
    time::{Duration, SystemTime},
};

fn fixture(dir: &Path) -> Telemetry {
    let mut t = Telemetry::new("shell", Path::new("/example"));
    t.discovery.source = Some(Source::Folder(dir.to_path_buf()));
    t.discovery.started = SystemTime::UNIX_EPOCH;
    t
}

#[test]
fn codex_uses_running_totals_without_recounting_cached_input_or_reasoning() {
    let tmp = tempfile::tempdir().unwrap();
    let mut file = File::create(tmp.path().join("codex.jsonl")).unwrap();
    writeln!(
        file,
        "{}",
        json!({"type":"session_meta","payload":{"id":"one","cwd":"/example"}})
    )
    .unwrap();
    writeln!(
        file,
        "{}",
        json!({"type":"turn_context","payload":{"model":"model-A"}})
    )
    .unwrap();
    writeln!(
        file,
        "{}",
        json!({"timestamp":"2026-01-01T00:00:00Z","payload":{"type":"task_started"}})
    )
    .unwrap();
    let usage = json!({"timestamp":"2026-01-01T00:00:02Z","type":"event_msg","payload":{"type":"token_count","info":{
        "total_token_usage":{"input_tokens":200,"cached_input_tokens":90,"reasoning_output_tokens":5,"output_tokens":30,"total_tokens":230},
        "last_token_usage":{"total_tokens":120},"model_context_window":200}}});
    write!(file, "{usage}").unwrap();
    let mut t = fixture(tmp.path()).with_session_id("one");
    t.poll();
    assert_eq!(t.snapshot().model, "model-A");
    assert_eq!(t.snapshot().tokens, 0);
    writeln!(file, "\n{usage}").unwrap();
    t.poll();
    let m = t.snapshot();
    assert_eq!(
        (m.input, m.cache_read, m.output, m.tokens),
        (110, 90, 30, 230)
    );
    assert_eq!(m.context_pct, Some(60.0));
    assert_eq!(m.tps, Some(15.0));
    assert!(m.cost_usd.is_none());
    assert_eq!(
        t.log.as_ref().unwrap().offset,
        file.metadata().unwrap().len()
    );
    t.poll();
    assert_eq!(m, t.snapshot());
}

#[test]
fn claude_filters_foreign_sessions_and_duplicates() {
    let tmp = tempfile::tempdir().unwrap();
    let mut t = fixture(tmp.path()).with_session_id("abc");
    let mut file = File::create(tmp.path().join("claude.jsonl")).unwrap();
    writeln!(file, "malformed").unwrap();
    writeln!(
        file,
        "{}",
        json!({"type":"user","sessionId":"abc","cwd":"/example"})
    )
    .unwrap();
    for (session, id) in [("abc", "m1"), ("abc", "m1"), ("other", "m3"), ("abc", "m2")] {
        writeln!(
            file,
            "{}",
            json!({"type":"assistant","sessionId":session,"message":{
            "id":id,"model":"claude","usage":{"input_tokens":100,"cache_read_input_tokens":50,
                "cache_creation_input_tokens":25,"output_tokens":10}}})
        )
        .unwrap();
    }
    t.poll();
    let m = t.snapshot();
    assert_eq!(
        (m.input, m.output, m.cache_read, m.cache_write, m.tokens),
        (200, 20, 100, 50, 370)
    );
    assert_eq!(m.model, "claude");
}

#[test]
fn learns_partial_headers_and_rechecks_after_compaction() {
    let tmp = tempfile::tempdir().unwrap();
    let mut t = fixture(tmp.path());
    let path = tmp.path().join("run.jsonl");
    let mut file = File::create(&path).unwrap();
    write!(file, "{{\"type\":\"session\",").unwrap();
    t.poll();
    assert!(t.log.is_none());
    writeln!(file, "\"id\":\"ok\",\"cwd\":\"/example\"}}").unwrap();
    for output in [2, 8, 8, 2] {
        writeln!(
            file,
            "{}",
            json!({"id":"same", "usage":{"output":output,"input":3}})
        )
        .unwrap();
    }
    t.poll();
    assert_eq!(t.snapshot().tokens, 11);
    fs::write(
        &path,
        "{\"type\":\"session\",\"id\":\"foreign\",\"cwd\":\"/example\"}\n",
    )
    .unwrap();
    t.poll();
    t.poll();
    assert!(t.log.is_none());
    assert_eq!(t.snapshot().tokens, 0);
}

#[test]
fn active_sessions_do_not_share_transcripts_or_pick_old_workspaces() {
    let tmp = tempfile::tempdir().unwrap();
    fs::write(
        tmp.path().join("a.jsonl"),
        "{\"type\":\"session\",\"cwd\":\"/other\",\"id\":\"wrong\"}\n",
    )
    .unwrap();
    fs::write(
        tmp.path().join("b.jsonl"),
        "{\"type\":\"session\",\"cwd\":\"/example\",\"id\":\"ok\"}\n",
    )
    .unwrap();
    let mut a = fixture(tmp.path());
    let mut b = fixture(tmp.path());
    b.discovery.started = SystemTime::now() + Duration::from_secs(1);
    b.poll();
    assert!(b.log.is_none());
    b = fixture(tmp.path());
    a.poll();
    b.poll();
    assert_eq!(a.log.as_ref().unwrap().id, "ok");
    assert!(b.log.is_none());
    fs::write(
        tmp.path().join("c.jsonl"),
        "{\"type\":\"session\",\"cwd\":\"/example\",\"id\":\"new\"}\n",
    )
    .unwrap();
    b.poll();
    assert_eq!(b.log.as_ref().unwrap().id, "new");
}

#[test]
fn kimi_follows_only_new_matching_index_rows_and_turn_usage() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().to_owned();
    let mut index = File::create(home.join("session_index.jsonl")).unwrap();
    let mut t = fixture(&home);
    let entry = |id: &str| {
        json!({"sessionId":id, "workDir":"/example",
        "sessionDir":home.join("sessions/wd_demo").join(id)})
    };
    writeln!(index, "{}", entry("old")).unwrap();
    t.discovery.source = Some(Source::Kimi {
        home: home.clone(),
        offset: index.metadata().unwrap().len(),
    });
    writeln!(index, "{}", json!({"sessionId":"bad","workDir":"/example","sessionDir":home.join("outside/wd_demo/bad")})).unwrap();
    writeln!(index, "{}", entry("active")).unwrap();
    t.poll();
    assert!(t.log.is_none());
    let path = home.join("sessions/wd_demo/active/agents/main");
    fs::create_dir_all(&path).unwrap();
    let mut wire = File::create(path.join("wire.jsonl")).unwrap();
    for scope in ["turn", "session"] {
        writeln!(
            wire,
            "{}",
            json!({"type":"usage.record","usageScope":scope,"model":"kimi",
            "usage":{"inputOther":100,"output":20,"inputCacheRead":11,"inputCacheCreation":2}})
        )
        .unwrap();
    }
    t.poll();
    assert_eq!(t.snapshot().tokens, 133);
    assert_eq!(t.log.as_ref().unwrap().id, "active");
}

#[test]
fn pi_handles_a_large_tool_record_and_only_displays_native_costs() {
    let tmp = tempfile::tempdir().unwrap();
    let mut file = File::create(tmp.path().join("pi.jsonl")).unwrap();
    writeln!(
        file,
        "{}",
        json!({"type":"session","cwd":"/example","id":"pi-1"})
    )
    .unwrap();
    file.write_all(&vec![b'x'; MAX_LINE + 1]).unwrap();
    writeln!(file, "\n{}", json!({"type":"message","id":"msg-1","message":{"role":"assistant",
        "model":"some-model","usage":{"input":10,"output":20,"cacheRead":4,"cacheWrite":7,"cost":{"total":0.33}}}})).unwrap();
    let mut t = fixture(tmp.path());
    t.poll();
    assert_eq!(t.snapshot().tokens, 41);
    assert_eq!(t.snapshot().cost_usd, Some(0.33));
}

#[test]
fn fork_history_quota_and_response() {
    let mut t = Telemetry::new("shell", Path::new("/demo"));
    for v in [
        json!({"timestamp":100,"type":"session_meta","payload":{"forked_from_id":"p"}}),
        json!({"timestamp":50,"payload":{"info":{"total_token_usage":{"input_tokens":100,"cached_input_tokens":50,"output_tokens":18}}}}),
        json!({"timestamp":101,"payload":{"type":"user_message","message":"hello"}}),
        json!({"timestamp":104,"payload":{"type":"agent_message","message":"hi"}}),
        json!({"timestamp":110,"payload":{"model":"sonnet-xhigh","rate_limits":{"primary":{"window_minutes":300,"used_percent":14.5,"resets_at":1900000000},"secondary":{"window_minutes":10080,"used_percent":38,"resets_at":1900000123000i64}},"info":{"total_token_usage":{"input_tokens":132,"cached_input_tokens":60,"output_tokens":25}}}}),
    ] {
        t.ledger.apply(&v, &mut t.metrics);
    }
    let m = t.snapshot();
    assert_eq!(m.model, "sonnet");
    assert_eq!(m.effort, "xhigh");
    assert_eq!(m.tokens, 39);
    assert_eq!(m.cache_read, 10);
    assert_eq!(m.response_ms, Some(3));
    assert_eq!(t.messages().len(), 2);
    assert_eq!(m.five_hour.unwrap().used_pct, 14.5);
    assert_eq!(m.seven_day.unwrap().resets_at, 1900000123);
}
#[test]
fn isolated_profile_respects_config_root_and_rejects_symlinks() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let cwd = Path::new("/test");
    let t = Telemetry::for_profile("claude", cwd, Some(&root));
    assert!(
        matches!(t.discovery.source,Some(Source::Folder(path)) if path==root.join(".claude/projects/-test"))
    );
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&root, root.join(".codex")).unwrap();
        assert!(
            Telemetry::for_profile("codex", cwd, Some(&root))
                .discovery
                .source
                .is_none()
        );
    }
}

#[test]
fn terminal_only_never_discovers_cli_logs() {
    let mut t = Telemetry::terminal_only(Path::new("/example"));
    assert!(t.discovery.source.is_none());
    t.feed(b"\x1b]133;C\x07");
    t.poll();
    assert!(t.snapshot().transcript.is_none());
    assert!(t.messages().is_empty());
    assert!(t.log.is_none());
}
