//! End-to-end tests of the diagnostics module through its public API.

// `allow-unwrap-in-tests` only covers `#[test]` functions, not their helpers.
#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;
use termx_core::diagnostics::tracing::{self, debug, error, info, info_span, warn};
use termx_core::diagnostics::with_panic_context;
use termx_core::diagnostics::{
    Diagnostics, FIRST_ERRORS_RECORDS, LOG_TARGET, LogConfig, LogLevel, PANIC_TARGET,
    REPEATS_WRITTEN, Redactor, Retention, STARTUP_TARGET, log_files,
};

/// Set for the child process of the panic test: the directory to log into.
const PANIC_CHILD_DIR: &str = "TERMX_TEST_PANIC_LOG_DIR";

fn config(dir: &Path) -> LogConfig {
    LogConfig {
        dir: dir.to_owned(),
        level: LogLevel::Info,
        stderr: false,
        retention: Retention::default(),
        app_version: "1.2.3".to_owned(),
        webview_version: Some("605.1.15".to_owned()),
        redactor: Redactor::with_case_sensitivity(Some(Path::new("/home/ana")), true),
        // These tests are about what is written, not about how long a busy
        // test machine may take to write it.
        urgent_wait: std::time::Duration::from_secs(60),
    }
}

/// Runs `body` with logging going to `config.dir`, then returns the records
/// that were written, in order.
fn logged(config: LogConfig, body: impl FnOnce(&Diagnostics)) -> Vec<Value> {
    let dir = config.dir.clone();
    let (diagnostics, dispatch) = Diagnostics::build(config).unwrap();
    tracing::dispatcher::with_default(&dispatch, || body(&diagnostics));
    diagnostics.shutdown();
    read_records(&dir)
}

/// Everything in the log directory, oldest file first.
fn read_text(dir: &Path) -> String {
    log_files(dir)
        .unwrap()
        .iter()
        .filter(|file| !file.name.ends_with("-errors.log"))
        .map(|file| fs::read_to_string(&file.path).unwrap())
        .collect()
}

/// The records of the log proper, in order. The first-errors file holds
/// copies of some of them and is read with [`read_first_errors`].
fn read_records(dir: &Path) -> Vec<Value> {
    read_files(dir, |name| !name.ends_with("-errors.log"))
}

fn read_first_errors(dir: &Path) -> Vec<Value> {
    read_files(dir, |name| name.ends_with("-errors.log"))
}

fn read_files(dir: &Path, wanted: impl Fn(&str) -> bool) -> Vec<Value> {
    let mut records = Vec::new();
    for file in log_files(dir).unwrap() {
        if !wanted(&file.name) {
            continue;
        }
        let text = fs::read_to_string(&file.path).unwrap();
        assert!(text.is_empty() || text.ends_with('\n'), "{text:?}");
        for line in text.lines() {
            let record: Value = serde_json::from_str(line)
                .unwrap_or_else(|error| panic!("not a JSON line ({error}): {line}"));
            records.push(record);
        }
    }
    records
}

/// A message that is different for every `index` even after numbers are
/// ignored, so that it is never taken for a repeat.
fn distinct(index: usize) -> String {
    let mut word = String::new();
    let mut rest = index;
    loop {
        word.push(char::from(b'a' + (rest % 26) as u8));
        rest /= 26;
        if rest == 0 {
            break;
        }
    }
    format!("problem {word}")
}

#[test]
fn logging_creates_the_file_and_writes_one_json_object_per_line() {
    let dir = tempfile::tempdir().unwrap();
    let log_dir = dir.path().join("logs");

    let records = logged(config(&log_dir), |_| {
        info!(session_id = 7, "session started");
        error!(command = "resize", error = %"no such session", attempts = 2, ok = false, "command failed");
    });

    // The log, and the copy of its first errors.
    assert_eq!(log_files(&log_dir).unwrap().len(), 2);
    assert_eq!(records.len(), 2);

    let first = &records[0];
    assert_eq!(first["level"], "INFO");
    assert_eq!(first["msg"], "session started");
    assert_eq!(first["target"], "diagnostics");
    assert_eq!(first["fields"]["session_id"], 7);

    let second = &records[1];
    assert_eq!(second["level"], "ERROR");
    assert_eq!(second["msg"], "command failed");
    assert_eq!(second["fields"]["command"], "resize");
    assert_eq!(second["fields"]["error"], "no such session");
    assert_eq!(second["fields"]["attempts"], 2);
    assert_eq!(second["fields"]["ok"], false);
}

#[test]
fn every_record_has_the_documented_keys_in_the_documented_order() {
    let dir = tempfile::tempdir().unwrap();

    let records = logged(config(dir.path()), |_| warn!(code = 3, "careful"));
    let text = read_text(dir.path());

    let positions: Vec<usize> = [
        "\"ts\":",
        "\"level\":",
        "\"run\":",
        "\"target\":",
        "\"msg\":",
        "\"fields\":",
    ]
    .iter()
    .map(|key| {
        text.find(key)
            .unwrap_or_else(|| panic!("{key} missing in {text}"))
    })
    .collect();
    assert!(positions.is_sorted(), "{text}");

    let timestamp = records[0]["ts"].as_str().unwrap();
    assert_eq!(
        timestamp.len(),
        "2026-11-26T19:04:11.482Z".len(),
        "{timestamp}"
    );
    assert!(timestamp.ends_with('Z') && timestamp.as_bytes()[10] == b'T');
}

#[test]
fn all_records_of_a_launch_share_its_run_id() {
    let dir = tempfile::tempdir().unwrap();
    let mut run_id = String::new();

    let records = logged(config(dir.path()), |diagnostics| {
        run_id = diagnostics.run_id().to_owned();
        info!("one");
        info!("two");
    });

    assert_eq!(run_id.len(), 12);
    assert!(
        records
            .iter()
            .all(|record| record["run"] == run_id.as_str())
    );

    let second_launch = logged(config(dir.path()), |_| info!("three"));
    assert_eq!(
        second_launch.len(),
        3,
        "the log is appended to across launches"
    );
    assert_ne!(second_launch[2]["run"], run_id.as_str());
}

#[test]
fn the_level_decides_what_is_recorded() {
    let dir = tempfile::tempdir().unwrap();
    let emit = |_: &Diagnostics| {
        debug!("detail");
        info!("normal");
        error!("broken");
    };

    let at_info = logged(config(&dir.path().join("info")), emit);
    assert_eq!(at_info.len(), 2);

    let mut verbose = config(&dir.path().join("debug"));
    verbose.level = LogLevel::Debug;
    assert_eq!(logged(verbose, emit).len(), 3);

    let mut quiet = config(&dir.path().join("error"));
    quiet.level = LogLevel::Error;
    let at_error = logged(quiet, emit);
    assert_eq!(at_error.len(), 1);
    assert_eq!(at_error[0]["msg"], "broken");

    let mut off = config(&dir.path().join("off"));
    off.level = LogLevel::Off;
    assert!(logged(off, emit).is_empty());
}

#[test]
fn the_level_can_be_changed_while_logging() {
    let dir = tempfile::tempdir().unwrap();
    let records = logged(config(dir.path()), |diagnostics| {
        debug!("hidden");
        diagnostics.set_level(LogLevel::Debug);
        assert_eq!(diagnostics.level(), LogLevel::Debug);
        debug!("shown");
        diagnostics.set_level(LogLevel::Error);
        info!("hidden again");
        error!("broken");
    });
    let messages: Vec<&str> = records.iter().filter_map(|r| r["msg"].as_str()).collect();
    assert_eq!(messages, ["shown", "broken"]);
}

#[test]
fn the_home_directory_never_reaches_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = PathBuf::from("/home/ana/projects/termx/config.toml");

    logged(config(dir.path()), |_| {
        error!(path = %path.display(), debug_path = ?path, "cannot read /home/ana/.config/termx");
    });

    let text = read_text(dir.path());
    assert!(!text.contains("/home/ana"), "{text}");
    assert!(text.contains("~/projects/termx/config.toml"), "{text}");
    assert!(text.contains("cannot read ~/.config/termx"), "{text}");
}

#[test]
fn span_names_are_recorded_with_the_event() {
    let dir = tempfile::tempdir().unwrap();

    let records = logged(config(dir.path()), |_| {
        let _outer = info_span!("startup").entered();
        let _inner = info_span!("restore_sessions").entered();
        info!("restored");
    });

    assert_eq!(records[0]["span"], "startup>restore_sessions");
}

#[test]
fn the_startup_record_describes_the_application_and_the_platform() {
    let dir = tempfile::tempdir().unwrap();

    let records = logged(config(dir.path()), Diagnostics::log_startup);

    let record = &records[0];
    assert_eq!(record["target"], STARTUP_TARGET);
    assert_eq!(record["level"], "INFO");
    let fields = &record["fields"];
    assert_eq!(fields["app_version"], "1.2.3");
    assert_eq!(fields["core_version"], termx_core::version());
    assert_eq!(fields["os"], std::env::consts::OS);
    assert_eq!(fields["arch"], std::env::consts::ARCH);
    assert_eq!(fields["webview_version"], "605.1.15");
    assert_eq!(fields["log_level"], "info");
    assert!(!fields["os_version"].as_str().unwrap().is_empty());
    assert!(fields["locale"].is_string());
}

#[test]
fn rotation_keeps_the_log_within_its_limits_while_logging() {
    let dir = tempfile::tempdir().unwrap();
    let mut config = config(dir.path());
    config.retention = Retention {
        max_file_bytes: 4 * 1024,
        max_total_bytes: 16 * 1024,
        min_files_kept: 0,
        ..Retention::default()
    };

    let records = logged(config, |_| {
        for index in 0..2_000 {
            info!(
                index,
                "a record that is long enough to fill the files quickly"
            );
        }
    });

    let files = log_files(dir.path()).unwrap();
    assert!(files.len() > 1, "the log should have rotated");
    assert!(files.iter().all(|file| file.size <= 4 * 1024), "{files:?}");
    assert!(files.iter().map(|file| file.size).sum::<u64>() <= 16 * 1024);
    // The newest records survive, complete and in order.
    assert_eq!(records.last().unwrap()["fields"]["index"], 1_999);
    let indexes: Vec<u64> = records
        .iter()
        .map(|record| record["fields"]["index"].as_u64().unwrap())
        .collect();
    assert!(indexes.is_sorted());
}

#[test]
fn the_bundle_exported_from_a_live_logger_contains_its_records() {
    let dir = tempfile::tempdir().unwrap();
    let log_dir = dir.path().join("logs");
    let dest = dir.path().join("out");
    let (diagnostics, dispatch) = Diagnostics::build(config(&log_dir)).unwrap();
    tracing::dispatcher::with_default(&dispatch, || error!("something broke"));
    diagnostics.shutdown();

    let bundle = diagnostics.export_bundle(&dest).unwrap();

    let mut archive = zip::ZipArchive::new(fs::File::open(&bundle).unwrap()).unwrap();
    assert!(archive.by_name("system-info.json").is_ok());
    let files = log_files(&log_dir).unwrap();
    let main = files
        .iter()
        .find(|file| file.name.ends_with("-000.log"))
        .unwrap();
    let name = format!("logs/{}", main.name);
    let log = std::io::read_to_string(archive.by_name(&name).unwrap()).unwrap();
    assert!(log.contains("something broke"));
}

#[test]
fn a_panic_on_any_thread_is_recorded_and_the_default_behaviour_is_kept() {
    // The child half: started by the parent half below with the variable
    // set. It installs the real global logger and panics, which makes this
    // test fail in the child process only.
    if let Some(dir) = std::env::var_os(PANIC_CHILD_DIR) {
        let mut config = config(Path::new(&dir));
        // The panic record does not depend on the level.
        config.level = LogLevel::Off;
        let _diagnostics = Diagnostics::init(config).unwrap();

        let worker = std::thread::Builder::new()
            .name("pty-reader".to_owned())
            .spawn(|| panic!("worker failed in /home/ana/project"))
            .unwrap();
        assert!(worker.join().is_err());
        let caught = std::panic::catch_unwind(|| {
            with_panic_context("command", "resize_session", || {
                with_panic_context("session", "7", || panic!("command failed inside"))
            })
        });
        assert!(caught.is_err());
        panic!("main failed with code {}", 42);
    }

    let dir = tempfile::tempdir().unwrap();
    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "a_panic_on_any_thread_is_recorded_and_the_default_behaviour_is_kept",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(PANIC_CHILD_DIR, dir.path())
        .env("RUST_BACKTRACE", "0")
        .output()
        .unwrap();

    // The default hook still ran: the process failed and said why on stderr.
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "the child should fail: {stderr}");
    assert!(stderr.contains("worker failed in"), "{stderr}");
    assert!(stderr.contains("main failed with code 42"), "{stderr}");

    let records = read_records(dir.path());
    let panics: Vec<&Value> = records
        .iter()
        .filter(|record| record["target"] == PANIC_TARGET)
        .collect();
    assert_eq!(panics.len(), 3, "{records:?}");

    let worker = &panics[0];
    assert_eq!(worker["level"], "ERROR");
    assert_eq!(worker["msg"], "panic");
    assert_eq!(worker["fields"]["message"], "worker failed in ~/project");
    assert_eq!(worker["fields"]["thread"], "pty-reader");
    let location = worker["fields"]["location"].as_str().unwrap();
    assert!(location.contains("diagnostics.rs:"), "{location}");
    assert!(!worker["fields"]["backtrace"].as_str().unwrap().is_empty());

    // What the thread was doing is part of the record...
    let command = &panics[1];
    assert_eq!(command["fields"]["message"], "command failed inside");
    assert_eq!(command["fields"]["command"], "resize_session");
    assert_eq!(command["fields"]["session"], "7");
    assert!(worker["fields"].get("command").is_none());

    // ...and only for as long as it was doing it.
    let main = &panics[2];
    assert!(main["fields"].get("command").is_none());
    assert_eq!(main["fields"]["message"], "main failed with code 42");
    assert_eq!(main["run"], worker["run"]);
}

/// Set for the child process of the abort tests: the directory to log into.
const ABORT_CHILD_DIR: &str = "TERMX_TEST_ABORT_LOG_DIR";
/// How the child of the abort tests ends: `abort` or `exit`.
const ABORT_CHILD_MODE: &str = "TERMX_TEST_ABORT_MODE";
/// Errors the child logs right before it dies.
const ERRORS_BEFORE_DEATH: usize = 500;

/// Runs `test` again in a child process that logs errors and then dies
/// without any cleanup, and returns the error records found on disk.
fn errors_surviving(test: &str, mode: &str) -> Vec<Value> {
    let dir = tempfile::tempdir().unwrap();
    let output = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", test, "--nocapture", "--test-threads=1"])
        .env(ABORT_CHILD_DIR, dir.path())
        .env(ABORT_CHILD_MODE, mode)
        .output()
        .unwrap();
    assert!(
        !output.status.success(),
        "the child should not exit cleanly"
    );

    read_records(dir.path())
        .into_iter()
        .filter(|record| record["level"] == "ERROR")
        .collect()
}

/// The child half of the abort tests. Never returns when it is the child.
fn die_after_logging_if_child() {
    let Some(dir) = std::env::var_os(ABORT_CHILD_DIR) else {
        return;
    };
    let _diagnostics = Diagnostics::init(config(Path::new(&dir))).unwrap();
    for index in 0..ERRORS_BEFORE_DEATH {
        info!(index, "working");
        // Different every time, so that none is suppressed as a repeat.
        error!("{}", distinct(index));
    }
    error!("the cause of the crash");
    if std::env::var(ABORT_CHILD_MODE).as_deref() == Ok("abort") {
        std::process::abort();
    }
    std::process::exit(3);
}

#[test]
fn errors_logged_right_before_an_abort_are_on_disk() {
    die_after_logging_if_child();

    let errors = errors_surviving("errors_logged_right_before_an_abort_are_on_disk", "abort");

    assert_eq!(errors.len(), ERRORS_BEFORE_DEATH + 1);
    assert_eq!(errors.last().unwrap()["msg"], "the cause of the crash");
}

#[test]
fn errors_logged_right_before_exit_are_on_disk() {
    die_after_logging_if_child();

    let errors = errors_surviving("errors_logged_right_before_exit_are_on_disk", "exit");

    assert_eq!(errors.len(), ERRORS_BEFORE_DEATH + 1);
    assert_eq!(errors.last().unwrap()["msg"], "the cause of the crash");
}

#[test]
fn a_flood_of_low_level_records_cannot_push_out_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let mut config = config(dir.path());
    config.level = LogLevel::Debug;
    // Room for everything, so that what is missing was dropped, not pruned.
    config.retention.max_total_bytes = 1 << 30;
    config.retention.max_files = usize::MAX;

    let records = logged(config, |_| {
        for index in 0..200_000u32 {
            debug!(index, "noise");
            if index % 1_000 == 0 {
                error!("{}", distinct(index as usize));
            }
        }
        error!("the last error");
    });

    let errors: Vec<&Value> = records
        .iter()
        .filter(|record| record["level"] == "ERROR")
        .collect();
    assert_eq!(errors.len(), 201);
    assert_eq!(errors.last().unwrap()["msg"], "the last error");

    // Whatever noise did not fit in the queue is accounted for.
    let written = records
        .iter()
        .filter(|record| record["msg"] == "noise")
        .count() as u64;
    let dropped: u64 = records
        .iter()
        .filter(|record| record["target"] == LOG_TARGET)
        .map(|record| record["fields"]["dropped"].as_u64().unwrap())
        .sum();
    assert_eq!(written + dropped, 200_000);
}

#[test]
fn a_repeated_error_is_written_a_few_times_and_then_counted() {
    let dir = tempfile::tempdir().unwrap();

    let records = logged(config(dir.path()), |_| {
        for attempt in 0..100_000u32 {
            // The number in the message does not make it a different error.
            error!(attempt, "cannot reach the session, attempt {attempt}");
        }
        warn!("something else");
    });

    let written: Vec<&Value> = records
        .iter()
        .filter(|record| record["msg"].as_str().unwrap().starts_with("cannot reach"))
        .collect();
    assert_eq!(written.len(), REPEATS_WRITTEN as usize);
    assert_eq!(written[0]["msg"], "cannot reach the session, attempt 0");
    assert_eq!(written[0]["fields"]["attempt"], 0);

    let summaries: Vec<&Value> = records
        .iter()
        .filter(|record| record["fields"].get("repeated").is_some())
        .collect();
    assert_eq!(summaries.len(), 1, "{summaries:?}");
    assert_eq!(summaries[0]["level"], "ERROR");
    assert_eq!(summaries[0]["target"], "diagnostics");
    assert_eq!(
        summaries[0]["fields"]["repeated"],
        100_000 - u64::from(REPEATS_WRITTEN)
    );
    assert_eq!(
        summaries[0]["fields"]["message"],
        "cannot reach the session, attempt 0"
    );
    // A different record is not held back by the flood.
    assert!(
        records
            .iter()
            .any(|record| record["msg"] == "something else")
    );
    // And the log is a handful of lines, not a hundred thousand.
    assert!(records.len() < 20, "{} records", records.len());
}

#[test]
fn the_same_message_from_two_places_is_not_a_repeat() {
    let dir = tempfile::tempdir().unwrap();

    let records = logged(config(dir.path()), |_| {
        for _ in 0..REPEATS_WRITTEN + 20 {
            error!("it failed");
        }
        error!("it failed");
    });

    let written = records
        .iter()
        .filter(|record| record["msg"] == "it failed")
        .count();
    assert_eq!(written, REPEATS_WRITTEN as usize + 1);
}

#[test]
fn the_first_error_of_a_launch_survives_a_flood_of_other_errors() {
    let dir = tempfile::tempdir().unwrap();
    let mut config = config(dir.path());
    config.retention = Retention {
        max_file_bytes: 4 * 1024,
        max_total_bytes: 16 * 1024,
        min_files_kept: 0,
        ..Retention::default()
    };

    let records = logged(config, |_| {
        error!(code = 28, "the error that started it all");
        for index in 0..20_000 {
            error!("{}", distinct(index));
        }
    });

    // The log itself only has room for the end of the flood...
    assert!(
        records
            .iter()
            .all(|record| record["msg"] != "the error that started it all")
    );
    // ...and the first errors are still on disk.
    let first = read_first_errors(dir.path());
    assert_eq!(first[0]["msg"], "the error that started it all");
    assert_eq!(first[0]["fields"]["code"], 28);
    assert_eq!(first.len(), FIRST_ERRORS_RECORDS as usize);
}
