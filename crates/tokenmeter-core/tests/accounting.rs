use serde_json::{json, Value};
use std::{
    fs,
    io::{Read, Write},
    net::TcpListener,
    path::{Path, PathBuf},
    process::Command,
};
use tokenmeter_core::*;
const TS: &str = "2026-12-27T16:11:12Z";
const AG: &str = ".gemini/antigravity-cli/brain/sample/.system_generated/logs/transcript.jsonl";
fn write(root: &Path, path: &str, rows: &[Value]) -> PathBuf {
    let p = root.join(path);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    let mut body = String::from("bad json\n");
    for r in rows {
        body.push_str(&format!("{r}\n"));
    }
    let bytes = if path.ends_with(".zst") || path.ends_with(".zstd") {
        zstd::encode_all(body.as_bytes(), 1).unwrap()
    } else {
        body.into_bytes()
    };
    fs::write(&p, bytes).unwrap();
    p
}
fn ag(n: u64) -> Value {
    json!({"type":"PLANNER_RESPONSE","created_at":"2026-12-28T00:01:00+08:00","model":" gemini-4-neon ",
    "input_tokens":n,"cache_read_tokens":"8","cache_creation_input_tokens":1,"thoughts_token_count":2,"output_tokens":3})
}
fn sample(total: u64, last: u64) -> Value {
    let usage = |n| {
        if n == 0 {
            Value::Null
        } else {
            json!({"input_tokens":n*10,"cached_input_tokens":n*4,
        "cache_write_input_tokens":n,"output_tokens":n*5,"reasoning_output_tokens":n*2,"total_tokens":n*16})
        }
    };
    json!({"type":"event_msg","timestamp":TS,"payload":{"type":"token_count","info":{
        "total_token_usage":usage(total),"last_token_usage":usage(last)}}})
}
fn codex() -> Vec<Value> {
    vec![
        json!({"type":"session_meta","payload":{"id":"conversation"}}),
        json!({"type":"turn_context","payload":{"model":"gpt-6"}}),
        sample(0, 1),
        sample(1, 1),
        sample(2, 1),
        sample(0, 1),
        sample(4, 1),
        sample(4, 1),
        sample(2, 1),
    ]
}
fn claude() -> Vec<Value> {
    let row = |id, out, m| {
        json!({"type":"assistant","requestId":"req","timestamp":TS,"sessionId":"chat",
        "message":{"id":id,"model":m,"usage":{"input_tokens":3,"cache_read_input_tokens":8,"cache_creation_input_tokens":1,"output_tokens":out}}})
    };
    vec![
        row("", 1, "a"),
        row("msg", 10, "b"),
        row("msg", 10, "claude"),
        row("", 3, "c"),
    ]
}
fn dsh() -> Vec<Value> {
    let row = |n| {
        json!({"type":"assistant/message","time":1798387872000i64,"data":{"message":{"id":7,"source":{"model":"deepseek-v4"}},
        "usage":{"inputTokens":n,"cacheReadTokens":3,"cacheWriteTokens":4,"outputTokens":5}}})
    };
    vec![row(2), row(10)]
}
#[test]
fn antigravity_session_and_utc() {
    let t = tempfile::tempdir().unwrap();
    let p = write(t.path(), AG, &[ag(4)]);
    let b = &parse(&p, Provider::Antigravity).unwrap()[0];
    assert_eq!(b.key.bucket_hour, "2026-12-27T16:00:00Z");
    assert_eq!(b.key.model, "gemini-4-neon");
    assert!(b.counts.session_ids.contains("sample"));
    assert_eq!(b.counts.cache_read, 8);
}
#[test]
fn codex_mixed_reset_and_duplicate() {
    let t = tempfile::tempdir().unwrap();
    let p = write(t.path(), "run.jsonl", &codex());
    let b = &parse(&p, Provider::Codex).unwrap()[0];
    assert_eq!(
        b.counts,
        Counts {
            uncached_input: 30,
            cache_read: 20,
            cache_write: 5,
            reasoning_output: 10,
            other_output: 15,
            requests: 5,
            session_ids: ["conversation".into()].into()
        }
    );
}
#[test]
fn claude_largest_latest_request_alias() {
    let t = tempfile::tempdir().unwrap();
    let p = write(t.path(), "a.jsonl", &claude());
    let rows = parse(&p, Provider::ClaudeCode).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].key.model, "claude");
    assert_eq!(rows[0].counts.other_output, 10);
    assert_eq!(rows[0].counts.requests, 1);
}
#[test]
fn dsh_plain_compressed_and_bad_frame() {
    let t = tempfile::tempdir().unwrap();
    let paths = ["a.jsonl", "b.zst", "session.v4.jsonl.zstd"]
        .map(|n| write(t.path(), &format!(".dsh/sessions/chat/{n}"), &dsh()));
    assert_eq!(
        discover_with_extra(t.path(), t.path(), &EnvDirs::default(), &[])
            .unwrap()
            .len(),
        3
    );
    for p in &paths {
        let rows = parse(p, Provider::Dsh).unwrap();
        assert_eq!(rows[0].counts.uncached_input, 2);
        assert_eq!(rows[0].counts.requests, 1);
        assert!(rows[0].counts.session_ids.contains("chat"));
    }
    fs::write(&paths[1], b"bad").unwrap();
    assert!(parse(&paths[1], Provider::Dsh).is_err());
}
#[test]
fn python_reference_parity() {
    let t = tempfile::tempdir().unwrap();
    let home = t.path();
    write(home, AG, &[ag(5)]);
    write(home, ".codex/sessions/nested/run.JSONL", &codex());
    write(home, ".claude/projects/test/log.jsonl", &claude());
    write(home, ".dsh/sessions/chat/session.v4.jsonl.zstd", &dsh());
    let mut earlier = ag(1);
    earlier["created_at"] = json!("2026-12-27T15:40:00Z");
    write(
        home,
        "Antigravity/x/.system_generated/logs/Transcript.JSONL",
        &[ag(7), earlier],
    );
    let rows = State::default()
        .scan_with_env(home, home, &EnvDirs::default(), true)
        .unwrap();
    assert_eq!(rows.len(), 5);
    let reference =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../win-sync/win_token_sync.py");
    let actual = serde_json::to_value(rows).unwrap();
    // Public checkouts run against the same frozen reference output.
    let frozen: Value = serde_json::from_str(include_str!("synthetic.json")).unwrap();
    if reference.is_file() {
        let result = Command::new(if cfg!(windows) { "python" } else { "python3" })
            .arg("-B")
            .arg("-c")
            .arg(
                r#"
import importlib.util,sys,json,pathlib
spec=importlib.util.spec_from_file_location('reference',sys.argv[1])
w=importlib.util.module_from_spec(spec)
sys.modules[spec.name]=w
spec.loader.exec_module(w)
root=pathlib.Path(sys.argv[2])
print(json.dumps(w.scan(w.discover(root,root),{},[],{'env':'win-pc'},True,'')[1]))
"#,
            )
            .arg(reference)
            .arg(home)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let expected: Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(actual, expected);
        println!("Compared all five hourly buckets with win_token_sync.py");
    }
    assert_eq!(actual, frozen);
}
#[test]
fn summary_boundaries_prices_and_53_week_heatmap() {
    let t = tempfile::tempdir().unwrap();
    let mut yesterday = ag(1);
    yesterday["created_at"] = json!("2026-12-27T15:59:59Z");
    let p = write(t.path(), AG, &[ag(1_000_000), yesterday]);
    let mut rows = parse(&p, Provider::Antigravity).unwrap();
    let report = |rows: &[Bucket], range| {
        summary(rows, range, "win-pc", "all", TS.parse().unwrap()).unwrap()
    };
    let s = report(&rows, "24h");
    assert_eq!(s["headline"]["total_tokens"], 1_000_029);
    assert_eq!(s["headline"]["session_count"], 1);
    assert_eq!(s["budget_metrics"]["today_tokens"], 1_000_014);
    assert_eq!(s["budget_metrics"]["month_tokens"], 1_000_029);
    assert_eq!(s["totals"]["cache_saved_usd"], 0.000018);
    assert_eq!(s["series"].as_array().unwrap().len(), 24);
    assert_eq!(s["series"][23]["label"], "00:00");
    assert_eq!(s["heatmap_days"].as_array().unwrap().len(), 365);
    let weeks: std::collections::BTreeSet<_> = s["heatmap_days"]
        .as_array()
        .unwrap()
        .iter()
        .map(|day| {
            let date = day["day"]
                .as_str()
                .unwrap()
                .parse::<chrono::NaiveDate>()
                .unwrap();
            date.format("%G-%V").to_string()
        })
        .collect();
    assert_eq!(weeks.len(), 53);
    assert_eq!(s["heatmap_days"][364]["day"], "2026-12-28");
    assert_eq!(s["by_day"][0]["tokens"], 1_000_014);
    for (range, len) in [("7d", 7), ("30d", 30), ("90d", 90), ("all", 2)] {
        assert_eq!(
            report(&rows, range)["series"].as_array().unwrap().len(),
            len
        );
    }
    rows[0].key.bucket_hour = "2026-01-01T00:00:00Z".into();
    assert_eq!(report(&rows, "all")["series_granularity"], "week");
    rows[0].key.bucket_hour = "2023-01-01T00:00:00Z".into();
    let all = report(&rows, "all");
    assert_eq!(all["series_granularity"], "month");
    assert!(all["heatmap_days"].as_array().unwrap().len() > 1000);
    assert_eq!(
        summary(&rows, "7d", "win-pc", "codex", TS.parse().unwrap()).unwrap()["headline"]
            ["total_tokens"],
        0
    );
}
#[test]
fn incremental_deletion_retry_and_isolation() {
    let t = tempfile::tempdir().unwrap();
    let h = t.path();
    let state = h.join("state.json");
    let server = "https://usage.example.com";
    let p = write(h, AG, &[ag(1)]);
    let q = write(h, &AG.replace("sample", "other"), &[ag(2)]);
    let mut s = State::default();
    assert_eq!(
        s.scan_with_env(h, h, &EnvDirs::default(), false).unwrap()[0]
            .counts
            .uncached_input,
        3
    );
    s.upload(&state, server, "win-pc", false, |_, _| Ok(()))
        .unwrap();
    let mut s = State::load(&state).unwrap();
    s.scan_with_env(h, h, &EnvDirs::default(), false).unwrap();
    assert_eq!(
        s.upload(&state, server, "win-pc", false, |_, _| panic!())
            .unwrap(),
        0
    );
    write(h, AG, &[ag(123)]);
    assert_eq!(
        s.scan_with_env(h, h, &EnvDirs::default(), false).unwrap()[0]
            .counts
            .uncached_input,
        125
    );
    fs::remove_file(p).unwrap();
    assert_eq!(
        s.scan_with_env(h, h, &EnvDirs::default(), false).unwrap()[0]
            .counts
            .uncached_input,
        2
    );
    assert!(s
        .upload(&state, server, "another", false, |_, _| anyhow::bail!(
            "offline"
        ))
        .is_err());
    fs::remove_file(q).unwrap();
    let mut s = State::load(&state).unwrap();
    assert!(s
        .scan_with_env(h, h, &EnvDirs::default(), false)
        .unwrap()
        .is_empty());
    for env in ["win-pc", "another"] {
        let n = s
            .upload(&state, server, env, false, |body, n| {
                let v: Value = serde_json::from_slice(&body)?;
                assert_eq!(n, 1);
                assert_eq!(v["buckets"][0]["requests"], 0);
                assert_eq!(v["buckets"][0]["session_ids"], json!([]));
                Ok(())
            })
            .unwrap();
        assert_eq!(n, 1);
    }
}
#[test]
fn encoded_limits() {
    let t = tempfile::tempdir().unwrap();
    let b = parse(&write(t.path(), AG, &[ag(1)]), Provider::Antigravity)
        .unwrap()
        .remove(0);
    assert_eq!(batches("win-pc", &vec![b.clone(); 501]).unwrap().len(), 2);
    let mut wide = b;
    wide.counts.session_ids = (0..999)
        .map(|i| format!("{}{}", i, "字".repeat(250)))
        .collect();
    let bodies = batches("win-pc", &vec![wide; 7]).unwrap();
    assert_eq!(bodies.len(), 2);
    assert!(bodies.iter().all(|(bytes, _)| bytes.len() <= MAX_BODY));
}
#[test]
fn url_policy() {
    for host in [
        "localhost",
        "127.0.0.1",
        "10.3.4.5",
        "172.31.0.2",
        "192.168.10.2",
        "100.64.0.0",
        "100.127.255.255",
        "node.ts.net",
        "[::1]",
        "[fc00::1]",
        "[fd12::1]",
    ] {
        assert!(endpoint(&format!("http://{host}:8080/base")).is_ok());
    }
    assert!(endpoint("https://usage.example.com").is_ok());
    for bad in [
        "http://usage.example.com",
        "http://100.128.0.1",
        "http://172.32.0.1",
        "http://[fe80::1]",
        "https://x@localhost",
        "http://localhost:0",
        "http://localhost?q",
        "http://localhost#x",
        "http://localhost\\x",
        "ftp://localhost",
        "http://ts.net",
        "http://%6cocalhost",
    ] {
        assert!(endpoint(bad).is_err(), "{bad}");
    }
}
#[test]
fn redirects_rejected() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = std::thread::spawn(move || {
        let (mut sock, _) = listener.accept().unwrap();
        let mut buf = [0; 4096];
        let _n = sock.read(&mut buf).unwrap();
        write!(
            sock,
            "HTTP/1.1 302 Found\r\nLocation: /elsewhere\r\nContent-Length: 0\r\n\r\n"
        )
        .unwrap();
    });
    let r = Remote::new(&format!("http://{addr}"), &"x".repeat(5)).unwrap();
    assert!(r
        .summary("7d", "all", "all", false)
        .unwrap_err()
        .to_string()
        .contains("302"));
    handle.join().unwrap();
}

#[test]
fn http_contract_and_acknowledgement() {
    use std::io::{BufRead, BufReader};
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/base/", listener.local_addr().unwrap());
    let service = std::thread::spawn(move || {
        let reply = summary(&[], "7d", "win-pc", "all", TS.parse().unwrap()).unwrap();
        for (request, response) in [
            ("GET /base/api/v1/health", json!({"status":"ok"})),
            (
                "GET /base/api/v1/summary?range=7d&env=win-pc&provider=all&refresh=1",
                reply,
            ),
            (
                "POST /base/api/v1/ingest",
                json!({"status":"ok","upserted":1}),
            ),
            (
                "POST /base/api/v1/ingest",
                json!({"status":"ok","upserted":0}),
            ),
        ] {
            let (mut sock, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(&sock);
            let mut headers = String::new();
            while !headers.ends_with("\r\n\r\n") {
                assert!(reader.read_line(&mut headers).unwrap() > 0);
            }
            assert!(headers.starts_with(request));
            let lower = headers.to_ascii_lowercase();
            if !request.ends_with("health") {
                assert!(lower.contains("authorization: bearer "));
            }
            if request.starts_with("POST") {
                let len = lower
                    .lines()
                    .find_map(|s| s.strip_prefix("content-length: "))
                    .unwrap()
                    .parse::<usize>()
                    .unwrap();
                let mut body = vec![0; len];
                reader.read_exact(&mut body).unwrap();
                let payload: Value = serde_json::from_slice(&body).unwrap();
                assert_eq!(payload["env"], "win-pc");
                assert_eq!(payload["buckets"][0]["provider"], "antigravity");
                assert_eq!(payload["buckets"][0]["requests"], 1);
            }
            let bytes = response.to_string();
            write!(sock,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",bytes.len(),bytes).unwrap();
        }
    });
    let r = Remote::new(&url, &"x".repeat(4)).unwrap();
    r.health().unwrap();
    assert_eq!(
        r.summary("7d", "win-pc", "all", true).unwrap()["range"],
        "7d"
    );
    let t = tempfile::tempdir().unwrap();
    let rows = parse(&write(t.path(), AG, &[ag(4)]), Provider::Antigravity).unwrap();
    let (body, n) = batches("win-pc", &rows).unwrap().remove(0);
    r.ingest(body.clone(), n).unwrap();
    assert!(r.ingest(body, n).is_err());
    service.join().unwrap();
}

#[test]
fn failed_scan_preserves_previous_snapshot() {
    let t = tempfile::tempdir().unwrap();
    let home = t.path();
    let mut state = State::default();
    let p = write(home, ".dsh/sessions/chat/usage.zst", &dsh());
    let previous = state
        .scan_with_env(home, home, &EnvDirs::default(), false)
        .unwrap();
    fs::write(p, b"truncated").unwrap();
    assert!(state
        .scan_with_env(home, home, &EnvDirs::default(), false)
        .is_err());
    assert_eq!(previous, state.totals().unwrap());
}

#[test]
fn live_rate_primary_and_fallback() {
    let l1 = TcpListener::bind("127.0.0.1:0").unwrap();
    let l2 = TcpListener::bind("127.0.0.1:0").unwrap();
    let u1 = format!("http://{}/fail", l1.local_addr().unwrap());
    let u2 = format!(
        "http://{}/v1/latest?base=USD&symbols=CNY",
        l2.local_addr().unwrap()
    );
    let h1 = std::thread::spawn(move || {
        let (mut s, _) = l1.accept().unwrap();
        let mut buf = [0; 1024];
        let _ = s.read(&mut buf);
        let _ = write!(s, "HTTP/1.1 503 Unavailable\r\nContent-Length: 0\r\n\r\n");
    });
    let h2 = std::thread::spawn(move || {
        let (mut s, _) = l2.accept().unwrap();
        let mut buf = [0; 1024];
        let n = s.read(&mut buf).unwrap();
        let req = String::from_utf8_lossy(&buf[..n]);
        assert!(req.starts_with("GET /v1/latest?base=USD&symbols=CNY "));
        let body = r#"{"rates":{"CNY":6.682196}}"#;
        let _ = write!(
            s,
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
            body.len(),
            body
        );
    });
    let (rate, host) = live_rate_from(&[&u1, &u2]).unwrap();
    assert_eq!(rate, 6.6822);
    assert_eq!(host, "127.0.0.1");
    h1.join().unwrap();
    h2.join().unwrap();
}

#[test]
fn codex_archived_extra_bom_and_token_usage_record() {
    let t = tempfile::tempdir().unwrap();
    let home = t.path();
    let archived = home.join(".codex/archived_sessions/bom.jsonl");
    fs::create_dir_all(archived.parent().unwrap()).unwrap();
    let rec = json!({
        "timestamp": TS,
        "type": "token_usage_record",
        "payload": {
            "session_id": "arch-1",
            "response_id": "resp-1",
            "model": "gpt-6.3-astra",
            "usage": {
                "input_tokens": 1000,
                "cached_input_tokens": 400,
                "cache_write_input_tokens": 0,
                "reasoning_output_tokens": 100,
                "output_tokens": 300,
                "total_tokens": 1300
            }
        }
    });
    let mut bytes = vec![0xEF, 0xBB, 0xBF];
    bytes.extend_from_slice(format!("{rec}\n{rec}\n").as_bytes());
    fs::write(&archived, bytes).unwrap();
    let extra_root = home.join("custom-codex");
    write(&extra_root, "sessions/run.jsonl", &codex());

    let mut state = State::default();
    let report = state
        .scan_resilient(home, home, &EnvDirs::default(), &[extra_root], true)
        .unwrap();
    assert_eq!(report.discovered.get(&Provider::Codex), Some(&2));
    assert!(report.skipped.is_empty());
    let arch = report
        .rows
        .iter()
        .find(|b| b.key.model == "gpt-6.3-astra")
        .unwrap();
    assert_eq!(arch.counts.uncached_input, 600);
    assert_eq!(arch.counts.cache_read, 400);
    assert_eq!(arch.counts.reasoning_output, 100);
    assert_eq!(arch.counts.other_output, 200);
    assert_eq!(arch.counts.requests, 1);
}

#[test]
fn resilient_scan_skips_bad_file_without_blocking_codex() {
    let t = tempfile::tempdir().unwrap();
    let home = t.path();
    let bad = write(home, ".dsh/sessions/chat/usage.zst", &dsh());
    let mut state = State::default();
    let first = state
        .scan_resilient(home, home, &EnvDirs::default(), &[], false)
        .unwrap();
    assert_eq!(first.rows.len(), 1);
    fs::write(&bad, b"corrupt").unwrap();
    write(home, ".codex/sessions/2026/12/30/ok.jsonl", &codex());
    let second = state
        .scan_resilient(home, home, &EnvDirs::default(), &[], false)
        .unwrap();
    assert_eq!(second.skipped.len(), 1);
    assert_eq!(second.discovered.get(&Provider::Codex), Some(&1));
    assert!(second
        .rows
        .iter()
        .any(|b| b.key.provider == Provider::Codex));
    assert!(second.rows.iter().any(|b| b.key.provider == Provider::Dsh));
}

#[test]
fn codex_msix_container_discovery_and_watch_roots() {
    let t = tempfile::tempdir().unwrap();
    let home = t.path();
    write(
        home,
        "AppData/Local/Packages/OpenAI.Codex_2p2nqsd0c76g0/LocalCache/Local/.codex/sessions/2026/12/30/rollout.jsonl",
        &codex(),
    );
    let mut state = State::default();
    let report = state
        .scan_resilient(home, home, &EnvDirs::default(), &[], true)
        .unwrap();
    assert_eq!(report.discovered.get(&Provider::Codex), Some(&1));
    assert!(report
        .roots
        .iter()
        .any(|r| r.provider == Provider::Codex && r.files == 1));
    let watched = watch_roots(home, home, &EnvDirs::default(), &[]);
    assert_eq!(watched.len(), 1);
    assert!(watched[0]
        .to_string_lossy()
        .contains("OpenAI.Codex_2p2nqsd0c76g0"));
}

#[test]
fn parser_version_upgrade_reparses_legacy_empty_snapshot() {
    let t = tempfile::tempdir().unwrap();
    let home = t.path();
    let p = write(
        home,
        ".codex/sessions/legacy.jsonl",
        &[json!({
            "timestamp": TS,
            "type": "token_usage_record",
            "payload": {
                "session_id": "legacy-1",
                "response_id": "r-1",
                "model": "gpt-6",
                "usage": {
                    "input_tokens": 500,
                    "cached_input_tokens": 0,
                    "cache_write_input_tokens": 0,
                    "reasoning_output_tokens": 0,
                    "output_tokens": 100,
                    "total_tokens": 600
                }
            }
        })],
    );
    let meta = fs::metadata(&p).unwrap();
    let mtime_ns = meta
        .modified()
        .unwrap()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let state_path = home.join("state.json");
    let legacy_json = json!({
        "files": {
            p.to_string_lossy().to_string(): {
                "mtime_ns": mtime_ns,
                "size": meta.len(),
                "provider": "codex",
                "rows": []
            }
        },
        "destinations": {}
    });
    fs::write(&state_path, legacy_json.to_string()).unwrap();
    let mut state = State::load(&state_path).unwrap();
    let report = state
        .scan_resilient(home, home, &EnvDirs::default(), &[], false)
        .unwrap();
    assert_eq!(report.rows.len(), 1);
    assert_eq!(report.rows[0].counts.uncached_input, 500);
}

#[cfg(unix)]
#[test]
fn failed_directory_access_preserves_snapshots_without_zero_deletion() {
    use std::os::unix::fs::symlink;
    let t = tempfile::tempdir().unwrap();
    let home = t.path();
    let extra = home.join("wsl-share");
    let log = write(&extra, "sessions/run.jsonl", &codex());
    let mut state = State::default();
    let first = state
        .scan_resilient(
            home,
            home,
            &EnvDirs::default(),
            std::slice::from_ref(&extra),
            false,
        )
        .unwrap();
    assert_eq!(first.rows.len(), 1);
    // Disappearing configured root (e.g. unmounted drive / stopped WSL share) must retain snapshots.
    fs::remove_dir_all(&extra).unwrap();
    let missing = state
        .scan_resilient(
            home,
            home,
            &EnvDirs::default(),
            std::slice::from_ref(&extra),
            false,
        )
        .unwrap();
    assert_eq!(missing.rows, first.rows);
    assert!(!missing.skipped.is_empty());
    // Replace the extra root with a symlink loop to simulate a transient IO/UNC failure.
    let loop_b = home.join("wsl-loop-b");
    symlink(&loop_b, &extra).unwrap();
    symlink(&extra, &loop_b).unwrap();
    let second = state
        .scan_resilient(home, home, &EnvDirs::default(), &[extra], false)
        .unwrap();
    assert_eq!(second.rows, first.rows);
    assert!(!second.skipped.is_empty());
    assert!(log.to_string_lossy().contains("run.jsonl"));
}

#[test]
fn codex_zstd_rollout_dedup_and_world_state_model() {
    let t = tempfile::tempdir().unwrap();
    let home = t.path();
    // 1) Compressed Codex rollout whose model is only in `world_state` (plus empty turn_context).
    write(
        home,
        ".codex/sessions/2026/12/30/rollout-2026-12-30T10-00-00-ws.jsonl.zst",
        &[
            json!({"type": "world_state", "payload": {"full": true, "state": {"model": "gpt-6.3-astra"}}}),
            json!({"type": "turn_context", "payload": {"model": ""}}),
            sample(1, 1),
        ],
    );
    // 2) Sibling pair `.jsonl` + `.jsonl.zst` + `.jsonl.zstd` must be deduplicated (counted once).
    write(home, ".codex/sessions/2026/12/30/dup.jsonl", &codex());
    write(home, ".codex/sessions/2026/12/30/dup.jsonl.zst", &codex());
    write(home, ".codex/sessions/2026/12/30/dup.jsonl.zstd", &codex());
    // 2b) Compressed-only pair `.jsonl.zst` + `.jsonl.zstd` must also be deduplicated.
    write(home, ".codex/sessions/2026/12/30/onlyz.jsonl.zst", &codex());
    write(
        home,
        ".codex/sessions/2026/12/30/onlyz.jsonl.zstd",
        &codex(),
    );
    // 3) Compressed Claude Code transcript `.jsonl.zst`.
    write(home, ".claude/projects/demo/chat.jsonl.zst", &claude());

    let mut state = State::default();
    let report = state
        .scan_resilient(home, home, &EnvDirs::default(), &[], true)
        .unwrap();
    assert_eq!(report.discovered.get(&Provider::Codex), Some(&3));
    assert_eq!(report.discovered.get(&Provider::ClaudeCode), Some(&1));
    assert_eq!(
        report
            .roots
            .iter()
            .find(|r| r.provider == Provider::Codex)
            .unwrap()
            .files,
        3
    );

    let ws = report
        .rows
        .iter()
        .find(|b| b.key.model == "gpt-6.3-astra")
        .unwrap();
    assert_eq!(ws.counts.uncached_input, 6);
    assert_eq!(ws.counts.cache_read, 4);
    assert!(ws
        .counts
        .session_ids
        .contains("rollout-2026-12-30T10-00-00-ws"));

    let dup = report
        .rows
        .iter()
        .find(|b| b.key.provider == Provider::Codex && b.key.model == "gpt-6")
        .unwrap();
    assert_eq!(dup.counts.requests, 10);
}

#[test]
fn providers_preserve_wire_ids_and_cover_the_registry() {
    for client in tokscale_core::ClientId::iter() {
        let p = Provider::new(client.as_str());
        assert!(!p.display_name().is_empty());
        assert_eq!(json!(p), p.id());
    }
    for (alias, expected) in [
        (" Codex-CLI ", "codex"),
        ("Claude", "claude_code"),
        ("claude-desktop", "claude_code"),
        ("Claude-Code", "claude_code"),
        ("ANTIGRAVITY-EXTENSION", "antigravity"),
        ("antigravity-cli", "antigravity"),
        ("DSH", "dsh"),
    ] {
        assert_eq!(
            serde_json::from_value::<Provider>(json!(alias))
                .unwrap()
                .id(),
            expected
        );
    }
    assert_eq!(
        Provider::new("next_client-X").display_name(),
        "Next Client X"
    );
}

#[test]
fn local_platforms_diagnostics_and_deletion_safety() {
    fn write(home: &Path, file: &str, data: &[Value]) -> PathBuf {
        let path = home.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, format!("{}\n", data[0])).unwrap();
        path
    }
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let gemini = write(
        home,
        ".gemini/tmp/project/chats/session-1.json",
        &[json!({
            "sessionId":"gem","projectHash":"project","startTime":TS,"lastUpdated":TS,
            "messages":[{"id":"a","timestamp":TS,"type":"gemini","model":"gemini-2.0-flash","tokens":{"input":10,"output":5,"cached":0,"thoughts":0,"tool":0,"total":15}}]
        })],
    );
    write(
        home,
        ".local/share/opencode/storage/message/ses_1/msg_1.json",
        &[json!({
            "id":"msg_1","sessionID":"ses_1","role":"assistant","modelID":"claude-sonnet-4","providerID":"anthropic",
            "tokens":{"input":10,"output":5,"reasoning":0,"cache":{"read":0,"write":0}},"time":{"created":1798387872000i64}
        })],
    );
    write(
        home,
        ".qwen/projects/test/chats/run.jsonl",
        &[
            json!({"type":"assistant","model":"qwen3.5-plus","timestamp":TS,
        "sessionId":"q","usageMetadata":{"promptTokenCount":10,"candidatesTokenCount":5,"cachedContentTokenCount":0}}),
        ],
    );
    write(
        home,
        ".kimi/sessions/test/k/wire.jsonl",
        &[
            json!({"timestamp":1798387872.0,"message":{"type":"StatusUpdate","payload":{
        "token_usage":{"input_other":10,"output":5,"input_cache_read":0,"input_cache_creation":0},"message_id":"a"}}}),
        ],
    );
    for ext in ["rooveterinaryinc.roo-cline", "saoudrizwan.claude-dev"] {
        write(
            home,
            &format!(".config/Code/User/globalStorage/{ext}/tasks/task/ui_messages.json"),
            &[json!([{
                "type":"say","say":"api_req_started","ts":TS,"text":json!({"tokensIn":10,"tokensOut":5,"apiProtocol":"anthropic"}).to_string()
            }])],
        );
    }
    let mut state = State::default();
    let scan = |s: &mut State| {
        s.scan_resilient(home, home, &EnvDirs::default(), &[], false)
            .unwrap()
    };
    let result = scan(&mut state);
    for id in ["gemini", "opencode", "qwen", "kimi", "roocode", "cline"] {
        let platform = result
            .platforms
            .iter()
            .find(|p| p.provider.id() == id)
            .unwrap_or_else(|| panic!("{id}: {:?}", result.platforms));
        assert_eq!(
            (platform.files, platform.buckets),
            (1, 1),
            "{id}: {:?}",
            result.rows
        );
        assert!(platform
            .roots
            .iter()
            .any(|r| Path::new(r).starts_with(home)));
        let row = result
            .rows
            .iter()
            .find(|r| r.key.provider.id() == id)
            .unwrap();
        assert_eq!(
            (row.counts.uncached_input, row.counts.other_output),
            (10, 5),
            "{id}"
        );
    }
    let path = home.join("state.json");
    let server = "https://usage.example.com";
    state
        .upload(&path, server, "win-pc", false, |_, _| Ok(()))
        .unwrap();
    fs::write(&gemini, b"{").unwrap();
    assert_eq!(scan(&mut state).rows, result.rows);
    assert_eq!(
        state
            .upload(&path, server, "win-pc", false, |_, _| panic!())
            .unwrap(),
        0
    );
    fs::remove_file(gemini).unwrap();
    assert!(scan(&mut state).skipped.is_empty());
    assert_eq!(
        state
            .upload(&path, server, "win-pc", false, |body, _| {
                let v: Value = serde_json::from_slice(&body)?;
                assert_eq!(v["buckets"][0]["provider"], "gemini");
                assert_eq!(v["buckets"][0]["requests"], 0);
                Ok(())
            })
            .unwrap(),
        1
    );
}

#[test]
fn overlapping_standard_extra_and_msix_sessions_count_once() {
    let temp = tempfile::tempdir().unwrap();
    let h = temp.path();
    let mut event = sample(1, 1);
    for field in ["last_token_usage", "total_token_usage"] {
        event["payload"]["info"][field]["cache_write_input_tokens"] = json!(0);
    }
    let rows = [
        json!({"type":"session_meta","payload":{"id":"shared"}}),
        json!({"type":"turn_context","payload":{"model":"gpt-6"}}),
        event,
    ];
    for file in [
        ".codex/sessions/a.jsonl",
        "custom/sessions/b.jsonl",
        "custom/sessions/a.jsonl",
        "AppData/Local/Packages/OpenAI.Codex_a/LocalCache/UserProfile/.codex/sessions/c.jsonl.zst",
    ] {
        write(h, file, &rows);
    }
    let extras = [
        h.join(".codex"),
        h.join("custom"),
        h.join("custom/sessions"),
    ];
    let mut state = State::default();
    let report = state
        .scan_resilient(h, h, &EnvDirs::default(), &extras, true)
        .unwrap();
    assert_eq!(report.rows.len(), 1);
    assert_eq!(report.rows[0].counts.requests, 1);
    assert_eq!(report.rows[0].counts.uncached_input, 6);
}

#[test]
fn incomplete_scan_defers_pending_and_acknowledged_deletions() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let path = home.join("state.json");
    let server = "https://usage.example.com";
    let extra = home.join("offline");
    let log = write(home, AG, &[ag(4)]);
    let mut state = State::default();
    state
        .scan_with_env(home, home, &EnvDirs::default(), true)
        .unwrap();
    state
        .upload(&path, server, "sent", false, |_, _| Ok(()))
        .unwrap();
    assert!(state
        .upload(&path, server, "pending", false, |_, _| anyhow::bail!(
            "interrupted"
        ))
        .is_err());
    fs::remove_file(log).unwrap();
    write(home, ".codex/sessions/healthy.jsonl", &codex());
    let mut state = State::load(&path).unwrap();
    let scan = |s: &mut State| {
        s.scan_resilient(
            home,
            home,
            &EnvDirs::default(),
            std::slice::from_ref(&extra),
            false,
        )
        .unwrap()
    };
    assert!(!scan(&mut state).skipped.is_empty());
    for destination in ["sent", "pending"] {
        assert_eq!(
            state
                .upload(&path, server, destination, false, |body, n| {
                    let v: Value = serde_json::from_slice(&body)?;
                    assert_eq!(n, 1);
                    assert_eq!(v["buckets"][0]["provider"], "codex");
                    assert_eq!(v["buckets"][0]["requests"], 5);
                    Ok(())
                })
                .unwrap(),
            1
        );
    }
    fs::create_dir(&extra).unwrap();
    let mut state = State::load(&path).unwrap();
    assert!(scan(&mut state).skipped.is_empty());
    for destination in ["sent", "pending"] {
        assert_eq!(
            state
                .upload(&path, server, destination, false, |body, n| {
                    let v: Value = serde_json::from_slice(&body)?;
                    assert_eq!(n, 1);
                    assert_eq!(v["buckets"][0]["provider"], "antigravity");
                    assert_eq!(v["buckets"][0]["requests"], 0);
                    Ok(())
                })
                .unwrap(),
            1
        );
    }
}

#[test]
fn incremental_engine_cache_skips_unchanged_providers() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let codex_file = write(home, ".codex/sessions/run.jsonl", &codex());
    let gemini_file = home.join(".gemini/tmp/project/chats/session-1.json");
    fs::create_dir_all(gemini_file.parent().unwrap()).unwrap();
    let write_gemini = |input: u64| {
        fs::write(
            &gemini_file,
            format!(
                "{}\n",
                json!({
                    "sessionId": "gem-cache",
                    "projectHash": "project",
                    "startTime": TS,
                    "lastUpdated": TS,
                    "messages": [{
                        "id": "a",
                        "timestamp": TS,
                        "type": "gemini",
                        "model": "gemini-2.5-pro",
                        "tokens": {"input": input, "output": 5, "cached": 0, "thoughts": 0, "tool": 0, "total": input + 5}
                    }]
                })
            ),
        )
        .unwrap();
    };
    write_gemini(10);
    let qwen_file = home.join(".qwen/projects/test/chats/run.jsonl");
    fs::create_dir_all(qwen_file.parent().unwrap()).unwrap();
    fs::write(
        &qwen_file,
        format!(
            "{}\n",
            json!({
                "type": "assistant",
                "model": "qwen3.5-plus",
                "timestamp": TS,
                "sessionId": "q-cache",
                "usageMetadata": {"promptTokenCount": 20, "candidatesTokenCount": 5, "cachedContentTokenCount": 0}
            })
        ),
    )
    .unwrap();

    let mut state = State::default();
    let first = state
        .scan_resilient(home, home, &EnvDirs::default(), &[], false)
        .unwrap();
    assert_eq!(first.parsed_engine_providers, 3);

    // Unchanged second scan hits cache for all tokscale providers (0 re-parses).
    let second = state
        .scan_resilient(home, home, &EnvDirs::default(), &[], false)
        .unwrap();
    assert_eq!(second.parsed_engine_providers, 0);
    assert_eq!(second.rows, first.rows);

    // Updating only Codex re-parses ONLY Codex (1 provider), keeping Gemini & Qwen cached.
    let mut more_codex = codex();
    more_codex.push(sample(6, 2));
    write(home, ".codex/sessions/run.jsonl", &more_codex);
    assert!(codex_file.exists());
    let third = state
        .scan_resilient(home, home, &EnvDirs::default(), &[], false)
        .unwrap();
    assert_eq!(third.parsed_engine_providers, 1);

    // Updating only Gemini re-parses ONLY Gemini (1 provider), keeping Codex & Qwen cached.
    write_gemini(12345);
    let fourth = state
        .scan_resilient(home, home, &EnvDirs::default(), &[], false)
        .unwrap();
    assert_eq!(fourth.parsed_engine_providers, 1);
    let gem_row = fourth
        .rows
        .iter()
        .find(|r| r.key.provider.id() == "gemini")
        .unwrap();
    assert_eq!(gem_row.counts.uncached_input, 12345);

    // Full scan bypasses cache and re-parses all three tokscale providers.
    let fifth = state
        .scan_resilient(home, home, &EnvDirs::default(), &[], true)
        .unwrap();
    assert_eq!(fifth.parsed_engine_providers, 3);
}

#[test]
fn codex_forked_replay_archived_dup_and_stale_regression_do_not_inflate() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();

    let ev = |tot_in: u64, tot_cached: u64, tot_out: u64, last_in: u64, last_out: u64| {
        json!({
            "type": "event_msg",
            "timestamp": TS,
            "payload": {
                "type": "token_count",
                "info": {
                    "total_token_usage": {
                        "input_tokens": tot_in,
                        "cached_input_tokens": tot_cached,
                        "output_tokens": tot_out,
                        "reasoning_output_tokens": 0,
                        "total_tokens": tot_in + tot_out
                    },
                    "last_token_usage": {
                        "input_tokens": last_in,
                        "cached_input_tokens": 0,
                        "output_tokens": last_out,
                        "reasoning_output_tokens": 0,
                        "total_tokens": last_in + last_out
                    }
                }
            }
        })
    };

    // Parent rollout with an out-of-order stale cumulative snapshot (100M -> 99.5M -> 100M).
    let parent = vec![
        json!({"type": "session_meta", "payload": {"id": "parent-uuid"}}),
        json!({"type": "turn_context", "payload": {"model": "gpt-5.4"}}),
        ev(100_000_000, 90_000_000, 1_000_000, 1_000_000, 10_000),
        ev(99_500_000, 89_500_000, 995_000, 500_000, 5_000),
        ev(100_000_000, 90_000_000, 1_000_000, 1_000_000, 10_000),
    ];
    let p_file = write(home, ".codex/sessions/2026/08/26/rollout-parent.jsonl", &parent);
    // Exact duplicate in archived_sessions must count once.
    write(home, ".codex/archived_sessions/rollout-parent-archived.jsonl", &parent);
    // Forked child rollout replaying parent history must NOT be re-counted.
    let child = vec![
        json!({"type": "session_meta", "payload": {"id": "child-uuid", "forked_from_id": "parent-uuid", "source": "user"}}),
        json!({"type": "turn_context", "payload": {"model": "gpt-5.4"}}),
        ev(100_000_000, 90_000_000, 1_000_000, 1_000_000, 10_000),
    ];
    write(home, ".codex/sessions/2026/08/26/rollout-child.jsonl", &child);

    // Direct collect.rs parser must also ignore the stale regression without inflating.
    let direct = parse(&p_file, Provider::Codex).unwrap();
    assert_eq!(direct.len(), 1);
    assert_eq!(direct[0].counts.uncached_input, 10_000_000);
    assert_eq!(direct[0].counts.cache_read, 90_000_000);
    assert_eq!(direct[0].counts.other_output, 1_000_000);

    // Full scan across sessions + archived_sessions + forked child must emit only
    // the parent's actual turn usage (1M input + 10K output) once — NOT the 100M
    // carried total, NOT stale regressions, NOT archived copy, and NOT forked child replay.
    let mut state = State::default();
    let report = state
        .scan_resilient(home, home, &EnvDirs::default(), &[], false)
        .unwrap();
    let codex_rows: Vec<_> = report
        .rows
        .iter()
        .filter(|r| r.key.provider == Provider::Codex)
        .collect();
    assert_eq!(codex_rows.len(), 1);
    assert_eq!(codex_rows[0].counts.uncached_input, 1_000_000);
    assert_eq!(codex_rows[0].counts.cache_read, 0);
    assert_eq!(codex_rows[0].counts.other_output, 10_000);
    assert_eq!(codex_rows[0].counts.requests, 1);
}
