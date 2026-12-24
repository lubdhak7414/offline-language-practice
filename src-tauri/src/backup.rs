//! Whole-database backup/restore.
//!
//! `backup_to` uses SQLite's own `VACUUM INTO` (a single-statement, always
//! self-consistent snapshot — no need to pause writers or hold a lock across
//! multiple file copies). `validate_backup` opens the resulting file through
//! a **separate** connection (never the live pool) so a corrupt backup
//! cannot be mistaken for a working one just because sqlite happened to open
//! the file.
//!
//! Restore is staged, not applied live: `stage_restore` writes a validated
//! copy of the backup next to the live database as [`RESTORE_STAGE`], and
//! [`apply_pending_restore`] is the only thing that ever swaps it in — see
//! its doc for why that has to run before `tauri-plugin-sql` opens its pool.

use std::path::Path;

use sqlx::sqlite::SqliteConnectOptions;
use sqlx::Connection;

use crate::error::AppError;

/// Filename (inside the app's config dir, alongside `app.db`) that a staged
/// restore is copied to. Present only between "user picked a backup to
/// restore" and the next app start.
pub const RESTORE_STAGE: &str = "app.db.restore";
/// Filename the previous live database is rotated to when a staged restore
/// is applied — a safety net, not a history: only the newest rotation is
/// kept (each `apply_pending_restore` call removes the old one first).
pub const ROTATED: &str = "app.db.bak";

/// Row counts read back from a backup file, so the frontend can show the
/// user what a restore is actually about to install instead of a bare path.
#[derive(Clone, Debug, serde::Serialize)]
pub struct BackupInfo {
    pub cards: i64,
    pub reviews: i64,
    pub decks: i64,
}

/// Snapshot the live database to `dest` via `VACUUM INTO`.
///
/// Refuses when `dest` already exists — SQLite's `VACUUM INTO` would refuse
/// too, but failing here gives a clearer error than whatever sqlite's own
/// message would be, and does it before doing any I/O.
pub async fn backup_to(pool: &sqlx::SqlitePool, dest: &Path) -> Result<u64, AppError> {
    if dest.exists() {
        return Err(AppError::BadInput(format!(
            "backup destination already exists: {}",
            dest.display()
        )));
    }
    let dest_str = dest.to_string_lossy().into_owned();
    // `VACUUM INTO` takes its target as a string literal via a bound
    // parameter; sqlite writes a fully independent, compacted copy in one
    // statement, so there is no window where the destination file is a
    // half-written snapshot.
    sqlx::query("VACUUM INTO ?")
        .bind(&dest_str)
        .execute(pool)
        .await?;
    let meta = std::fs::metadata(dest)
        .map_err(|e| AppError::BadInput(format!("backup written but unreadable: {e}")))?;
    Ok(meta.len())
}

/// Open `src` through its own read-only connection and confirm it is a
/// usable backup: `PRAGMA integrity_check` must return exactly `"ok"`, and
/// `cards`/`review_logs`/`decks` must all exist. Returns their row counts.
///
/// Deliberately never touches the live pool — a corrupt or unrelated
/// sqlite file must not be able to affect the running app just by being
/// probed.
pub async fn validate_backup(src: &Path) -> Result<BackupInfo, AppError> {
    let opts = SqliteConnectOptions::new().filename(src).read_only(true);
    let mut conn = sqlx::sqlite::SqliteConnection::connect_with(&opts)
        .await
        .map_err(AppError::Db)?;

    let integrity: String = sqlx::query_scalar("PRAGMA integrity_check")
        .fetch_one(&mut conn)
        .await?;
    if integrity != "ok" {
        return Err(AppError::BadInput(format!(
            "backup failed integrity check: {integrity}"
        )));
    }

    for table in ["cards", "review_logs", "decks"] {
        let exists: Option<String> =
            sqlx::query_scalar("SELECT name FROM sqlite_master WHERE type = 'table' AND name = ?")
                .bind(table)
                .fetch_optional(&mut conn)
                .await?;
        if exists.is_none() {
            return Err(AppError::BadInput(format!(
                "backup is missing required table {table:?}"
            )));
        }
    }

    let cards: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM cards")
        .fetch_one(&mut conn)
        .await?;
    let reviews: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM review_logs")
        .fetch_one(&mut conn)
        .await?;
    let decks: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM decks")
        .fetch_one(&mut conn)
        .await?;
    conn.close().await?;
    Ok(BackupInfo {
        cards,
        reviews,
        decks,
    })
}

/// Write a checked copy of the backup at `src` to `db_dir/app.db.restore`.
///
/// The copy is made by SQLite, so rows still in a `-wal` file beside `src`
/// (as in an [`ROTATED`] file left by a crash) come with it. It is built under
/// a temporary name, validated and only then renamed into place, so a failed
/// or interrupted restore leaves nothing for the next start to install.
pub async fn stage_restore(src: &Path, db_dir: &Path) -> Result<BackupInfo, AppError> {
    let dest = db_dir.join(RESTORE_STAGE);
    let tmp = sidecar(&dest, ".tmp");
    remove_database(&tmp);
    let staged = write_stage(src, &tmp, &dest).await;
    if staged.is_err() {
        remove_database(&tmp);
    }
    staged
}

async fn write_stage(src: &Path, tmp: &Path, dest: &Path) -> Result<BackupInfo, AppError> {
    let opts = SqliteConnectOptions::new().filename(src).read_only(true);
    let mut conn = sqlx::sqlite::SqliteConnection::connect_with(&opts).await?;
    let copied = sqlx::query("VACUUM INTO ?")
        .bind(tmp.to_string_lossy().into_owned())
        .execute(&mut conn)
        .await;
    conn.close().await?;
    copied?;
    let info = validate_backup(tmp).await?;
    let failed = |e: std::io::Error| AppError::BadInput(format!("failed to stage restore: {e}"));
    std::fs::OpenOptions::new()
        .write(true)
        .open(tmp)
        .and_then(|f| f.sync_all())
        .map_err(failed)?;
    std::fs::rename(tmp, dest).map_err(failed)?;
    Ok(info)
}

/// Delete a staged restore that does not pass [`validate_backup`], such as the
/// partial copy an older version could leave behind. Run before
/// [`apply_pending_restore`].
pub async fn discard_invalid_stage(db_dir: &Path) {
    let stage = db_dir.join(RESTORE_STAGE);
    if !stage.is_file() {
        return;
    }
    if let Err(e) = validate_backup(&stage).await {
        eprintln!("discarding a staged restore that is not a usable backup: {e}");
        remove_database(&stage);
    }
}

fn remove_database(db: &Path) {
    let _ = std::fs::remove_file(db);
    for suffix in ["-journal", "-wal", "-shm"] {
        let _ = std::fs::remove_file(sidecar(db, suffix));
    }
}

/// If a staged restore exists in `db_dir`, install it in place of the live
/// database and return `true`; otherwise a no-op returning `false`.
///
/// Must run **before** `tauri-plugin-sql` opens its pool: swapping the file
/// out from under an already-open sqlite connection would at best be
/// ignored (the pool keeps its existing file descriptor) and at worst
/// corrupt the WAL. That ordering is handled by registering a tiny plugin
/// ahead of the SQL plugin in `lib.rs::run` — Tauri 2.11 keeps plugins in a
/// `Vec` and calls `initialize_all` in registration order, so an earlier
/// plugin's `setup` hook always finishes before a later one's starts.
///
/// Rotation, in order:
///
/// 1. The previous rotation is removed, **sidecars included** — only the
///    newest rotation is kept, and a stale `app.db.bak-wal` left behind would
///    be replayed onto the new `.bak` the next time anything opened it.
/// 2. The live `app.db` is renamed to `app.db.bak` (if it exists — a fresh
///    install may have none), and its WAL moves with it to `app.db.bak-wal`.
///    SQLite names a database's WAL `<file>-wal`, so the pair stays a
///    consistent database. The WAL has to travel: after a crash the newest
///    rows exist only there, and deleting it would leave the safety net
///    without them.
///    A rollback journal (a database installed by a restore is not in WAL
///    mode) moves the same way: left behind, SQLite would replay it onto
///    the database being installed.
/// 3. `app.db-shm` is dropped. It is only an index over the WAL and SQLite
///    rebuilds it, and nothing named `app.db-wal` may survive beside the
///    database being installed — it belongs to the file just rotated away.
/// 4. The staged file is renamed onto `app.db`. If that fails, the rotated
///    pair is renamed back, so the original database is never left missing.
pub fn apply_pending_restore(db_dir: &Path) -> Result<bool, AppError> {
    let stage = db_dir.join(RESTORE_STAGE);
    if !stage.is_file() {
        return Ok(false);
    }
    let live = db_dir.join("app.db");
    let rotated = db_dir.join(ROTATED);

    for stale in [
        &rotated,
        &sidecar(&rotated, "-wal"),
        &sidecar(&rotated, "-shm"),
        &sidecar(&rotated, "-journal"),
    ] {
        let _ = std::fs::remove_file(stale);
    }

    let had_live = live.is_file();
    if had_live {
        std::fs::rename(&live, &rotated).map_err(|e| {
            AppError::BadInput(format!("restore failed: could not rotate current db: {e}"))
        })?;
        // Best effort: a clean shutdown checkpoints and leaves no WAL at all.
        let _ = std::fs::rename(sidecar(&live, "-wal"), sidecar(&rotated, "-wal"));
        let _ = std::fs::rename(sidecar(&live, "-journal"), sidecar(&rotated, "-journal"));
    }
    // Unconditional: if the WAL could not travel, it still must not stay.
    let _ = std::fs::remove_file(sidecar(&live, "-wal"));
    let _ = std::fs::remove_file(sidecar(&live, "-shm"));
    let _ = std::fs::remove_file(sidecar(&live, "-journal"));

    if let Err(e) = std::fs::rename(&stage, &live) {
        if had_live {
            // Best-effort rollback: a failed install must not leave the
            // user with no database at all.
            let _ = std::fs::rename(&rotated, &live);
            let _ = std::fs::rename(sidecar(&rotated, "-wal"), sidecar(&live, "-wal"));
            let _ = std::fs::rename(sidecar(&rotated, "-journal"), sidecar(&live, "-journal"));
        }
        return Err(AppError::BadInput(format!(
            "restore failed: could not install staged db: {e}"
        )));
    }
    Ok(true)
}

/// `db` with `suffix` appended to its file name: SQLite's sidecar naming.
fn sidecar(db: &Path, suffix: &str) -> std::path::PathBuf {
    let mut name = db.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A real, file-backed migrated pool — **not** `db::testing::test_pool()`.
    ///
    /// `VACUUM INTO` is silently a no-op against a pool sqlx opened with the
    /// `SQLITE_OPEN_MEMORY` flag (which is exactly what `sqlite::memory:`
    /// sets): `sqlite3_exec` returns `SQLITE_OK` and no error, but the
    /// destination file is never written. Confirmed against libsqlite3
    /// directly (not an sqlx bug) — opening the same `:memory:` filename
    /// *without* that flag makes `VACUUM INTO` work normally, so it is
    /// specifically the flag, not in-memory storage in general. Production
    /// never hits this (the real pool is always file-backed), but a test of
    /// `backup_to` itself needs a real file on disk to exercise it.
    async fn file_pool(dir: &std::path::Path) -> sqlx::SqlitePool {
        let path = dir.join("source.db");
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect(&format!("sqlite://{}?mode=rwc", path.display()))
            .await
            .expect("file-backed pool");
        crate::db::testing::apply_range(&pool, 1..=7).await;
        pool
    }

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "olp-backup-test-{}-{}-{name}",
            std::process::id(),
            crate::db::now_unix()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[tokio::test]
    async fn backup_to_writes_a_file_validate_backup_accepts() {
        let dir = temp_dir("backup-ok");
        // File-backed on purpose: see `file_pool`. Against an in-memory pool
        // `VACUUM INTO` reports success and writes nothing, so this test
        // would assert on a file that was never created.
        let pool = file_pool(&dir).await;
        sqlx::query(
            "INSERT INTO cards (id, deck_id, content_front, content_back, created_at) \
             VALUES ('c1','default','F','B',0)",
        )
        .execute(&pool)
        .await
        .unwrap();
        let dest = dir.join("out.db");

        let bytes = backup_to(&pool, &dest).await.unwrap();
        assert!(bytes > 0);
        assert!(dest.is_file());

        let info = validate_backup(&dest).await.unwrap();
        assert_eq!(info.cards, 1);
        assert_eq!(info.decks, 1); // migration 4 seeds 'default'

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn backup_to_refuses_an_existing_destination() {
        let pool = crate::db::testing::test_pool().await;
        let dir = temp_dir("backup-exists");
        let dest = dir.join("out.db");
        std::fs::write(&dest, b"already here").unwrap();
        assert!(backup_to(&pool, &dest).await.is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn staging_a_database_keeps_rows_that_are_only_in_its_wal() {
        let live_dir = temp_dir("stage-wal-live");
        let crash = temp_dir("stage-wal-crash");
        let target = temp_dir("stage-wal-target");
        let live = wal_pool(&live_dir).await;
        insert_card(&live, "old", "OLD").await;
        snapshot(&live_dir, &crash);
        live.close().await;

        stage_restore(&crash.join("app.db"), &target).await.unwrap();
        assert!(apply_pending_restore(&target).unwrap());
        assert_eq!(
            fronts(&target.join("app.db")).await,
            vec!["OLD".to_string()]
        );

        for d in [live_dir, crash, target] {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    #[tokio::test]
    async fn a_failed_stage_leaves_nothing_to_install() {
        let dir = temp_dir("stage-fail");
        let pool = file_pool(&dir).await;
        insert_card(&pool, "a", "A").await;
        let backup = dir.join("backup.db");
        backup_to(&pool, &backup).await.unwrap();
        pool.close().await;
        let bytes = std::fs::read(&backup).unwrap();
        std::fs::write(&backup, &bytes[..bytes.len() / 2]).unwrap();
        let target = temp_dir("stage-fail-target");

        assert!(stage_restore(&backup, &target).await.is_err());
        assert_eq!(std::fs::read_dir(&target).unwrap().count(), 0);

        let _ = std::fs::remove_dir_all(dir);
        let _ = std::fs::remove_dir_all(target);
    }

    #[tokio::test]
    async fn a_bad_staged_file_is_discarded_and_the_live_database_stays() {
        let dir = temp_dir("stage-partial");
        std::fs::write(dir.join("app.db"), b"LIVE").unwrap();
        std::fs::write(dir.join(RESTORE_STAGE), b"SQLite format 3\0 cut short").unwrap();

        discard_invalid_stage(&dir).await;
        assert!(!apply_pending_restore(&dir).unwrap());
        assert_eq!(std::fs::read(dir.join("app.db")).unwrap(), b"LIVE");

        let _ = std::fs::remove_dir_all(dir);
    }

    /// A database left by a restore is in rollback-journal mode, so a crash
    /// leaves `app.db-journal`. It must stay with the database it belongs to,
    /// never be replayed onto the one being installed.
    #[tokio::test]
    async fn a_hot_journal_travels_with_the_rotated_database() {
        let live_dir = temp_dir("journal-live");
        let crash = temp_dir("journal-crash");
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect(&format!(
                "sqlite://{}?mode=rwc",
                live_dir.join("app.db").display()
            ))
            .await
            .unwrap();
        sqlx::query("PRAGMA journal_mode=DELETE;")
            .execute(&pool)
            .await
            .unwrap();
        crate::db::testing::apply_range(&pool, 1..=7).await;
        insert_card(&pool, "old", "OLD").await;
        // A one-page cache forces the open transaction into the main file.
        sqlx::query("PRAGMA cache_size=1;")
            .execute(&pool)
            .await
            .unwrap();
        let mut tx = pool.begin().await.unwrap();
        for i in 0..200 {
            sqlx::query(
                "INSERT INTO cards (id, deck_id, content_front, content_back, created_at) \
                 VALUES (?, 'default', ?, 'B', 0)",
            )
            .bind(format!("t{i}"))
            .bind("x".repeat(2000))
            .execute(&mut *tx)
            .await
            .unwrap();
        }
        for name in ["app.db", "app.db-journal"] {
            std::fs::copy(live_dir.join(name), crash.join(name)).unwrap();
        }
        tx.rollback().await.unwrap();

        let backup = live_dir.join("backup.db");
        sqlx::query("DELETE FROM cards")
            .execute(&pool)
            .await
            .unwrap();
        insert_card(&pool, "new", "NEW").await;
        backup_to(&pool, &backup).await.unwrap();
        pool.close().await;

        stage_restore(&backup, &crash).await.unwrap();
        assert!(apply_pending_restore(&crash).unwrap());
        assert_eq!(fronts(&crash.join("app.db")).await, vec!["NEW".to_string()]);
        // Opening the rotated pair rolls the unfinished transaction back.
        assert_eq!(fronts(&crash.join(ROTATED)).await, vec!["OLD".to_string()]);

        for d in [live_dir, crash] {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    #[tokio::test]
    async fn validate_backup_rejects_random_bytes() {
        let dir = temp_dir("garbage");
        let path = dir.join("garbage.db");
        std::fs::write(&path, b"not a sqlite file at all, just noise").unwrap();
        assert!(validate_backup(&path).await.is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `dir/app.db` in WAL mode with automatic checkpoints off, so rows
    /// written through it stay in `app.db-wal` instead of reaching the main
    /// file — the on-disk state a killed process leaves behind.
    async fn wal_pool(dir: &std::path::Path) -> sqlx::SqlitePool {
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect(&format!(
                "sqlite://{}?mode=rwc",
                dir.join("app.db").display()
            ))
            .await
            .expect("file-backed pool");
        sqlx::query("PRAGMA journal_mode=WAL;")
            .execute(&pool)
            .await
            .unwrap();
        crate::db::testing::apply_range(&pool, 1..=7).await;
        // The schema is checkpointed; from here on, writes stay in the WAL.
        sqlx::query("PRAGMA wal_checkpoint(TRUNCATE);")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("PRAGMA wal_autocheckpoint=0;")
            .execute(&pool)
            .await
            .unwrap();
        pool
    }

    async fn insert_card(pool: &sqlx::SqlitePool, id: &str, front: &str) {
        sqlx::query(
            "INSERT INTO cards (id, deck_id, content_front, content_back, created_at) \
             VALUES (?, 'default', ?, 'B', 0)",
        )
        .bind(id)
        .bind(front)
        .execute(pool)
        .await
        .unwrap();
    }

    /// Card fronts in `db`, read through a fresh connection — the way the
    /// next launch reads it. Migrations are not re-run: migration 3 is a bare
    /// `ALTER TABLE` and not re-runnable.
    async fn fronts(db: &std::path::Path) -> Vec<String> {
        let mut conn =
            sqlx::SqliteConnection::connect_with(&SqliteConnectOptions::new().filename(db))
                .await
                .unwrap();
        let rows = sqlx::query_scalar("SELECT content_front FROM cards ORDER BY content_front")
            .fetch_all(&mut conn)
            .await
            .unwrap();
        conn.close().await.unwrap();
        rows
    }

    /// Copy a database and its sidecars as they are right now, open
    /// connection and all: what is on disk after the process is killed.
    fn snapshot(from: &std::path::Path, to: &std::path::Path) {
        for name in ["app.db", "app.db-wal", "app.db-shm"] {
            let src = from.join(name);
            if src.exists() {
                std::fs::copy(&src, to.join(name)).unwrap();
            }
        }
    }

    /// A crashed live database whose row `OLD` exists only in its WAL, with a
    /// backup holding `NEW` staged beside it. Returns (crash dir, cleanup dirs).
    async fn crashed_with_staged_restore(
        tag: &str,
    ) -> (std::path::PathBuf, Vec<std::path::PathBuf>) {
        let live_dir = temp_dir(&format!("{tag}-live"));
        let crash = temp_dir(&format!("{tag}-crash"));
        let src_dir = temp_dir(&format!("{tag}-src"));

        let live = wal_pool(&live_dir).await;
        insert_card(&live, "old", "OLD").await;
        snapshot(&live_dir, &crash);
        live.close().await;
        let wal = std::fs::metadata(crash.join("app.db-wal"))
            .map(|m| m.len())
            .unwrap_or(0);
        assert!(wal > 0, "fixture must leave uncheckpointed WAL frames");

        let src = file_pool(&src_dir).await;
        insert_card(&src, "new", "NEW").await;
        let backup = src_dir.join("backup.db");
        backup_to(&src, &backup).await.unwrap();
        src.close().await;
        validate_backup(&backup).await.unwrap();
        stage_restore(&backup, &crash).await.unwrap();
        (crash.clone(), vec![live_dir, crash, src_dir])
    }

    #[tokio::test]
    async fn a_restore_over_a_crashed_wal_installs_only_the_backup() {
        let (crash, cleanup) = crashed_with_staged_restore("wal-install").await;

        assert!(apply_pending_restore(&crash).unwrap());
        assert!(
            !crash.join("app.db-wal").exists(),
            "old WAL beside the new db"
        );
        assert!(
            !crash.join("app.db-shm").exists(),
            "old SHM beside the new db"
        );
        assert_eq!(fronts(&crash.join("app.db")).await, vec!["NEW".to_string()]);

        for d in cleanup {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    #[tokio::test]
    async fn the_rotated_backup_keeps_rows_that_were_only_in_its_wal() {
        let (crash, cleanup) = crashed_with_staged_restore("wal-bak").await;

        assert!(apply_pending_restore(&crash).unwrap());
        // `.bak` is the safety net. After a crash, the newest rows exist only
        // in the WAL; deleting it would leave a net with a hole in it.
        assert_eq!(fronts(&crash.join(ROTATED)).await, vec!["OLD".to_string()]);

        for d in cleanup {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    #[tokio::test]
    async fn a_stale_rotated_wal_is_not_replayed_onto_the_new_backup() {
        let (crash, cleanup) = crashed_with_staged_restore("wal-stale").await;
        // Leftovers from an earlier rotation: a WAL for a `.bak` that is
        // about to be replaced. Replaying it would graft old pages onto the
        // new `.bak`.
        std::fs::write(crash.join(ROTATED), b"older rotation").unwrap();
        std::fs::write(crash.join(format!("{ROTATED}-wal")), b"stale wal").unwrap();
        std::fs::write(crash.join(format!("{ROTATED}-shm")), b"stale shm").unwrap();

        assert!(apply_pending_restore(&crash).unwrap());
        assert_eq!(fronts(&crash.join(ROTATED)).await, vec!["OLD".to_string()]);

        for d in cleanup {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    #[test]
    fn apply_pending_restore_is_a_no_op_with_no_stage_file() {
        let dir = temp_dir("noop");
        assert!(!apply_pending_restore(&dir).unwrap());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn apply_pending_restore_rotates_the_existing_database() {
        let dir = temp_dir("rotate");
        std::fs::write(dir.join("app.db"), b"old live db").unwrap();
        std::fs::write(dir.join("app.db-wal"), b"wal").unwrap();
        std::fs::write(dir.join(RESTORE_STAGE), b"new staged db").unwrap();

        let applied = apply_pending_restore(&dir).unwrap();
        assert!(applied);
        assert_eq!(std::fs::read(dir.join("app.db")).unwrap(), b"new staged db");
        assert_eq!(std::fs::read(dir.join(ROTATED)).unwrap(), b"old live db");
        assert!(!dir.join("app.db-wal").exists());
        assert_eq!(
            std::fs::read(dir.join(format!("{ROTATED}-wal"))).unwrap(),
            b"wal",
            "the WAL travels with its database"
        );
        assert!(!dir.join(RESTORE_STAGE).exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn apply_pending_restore_installs_cleanly_with_no_prior_database() {
        let dir = temp_dir("fresh");
        std::fs::write(dir.join(RESTORE_STAGE), b"new staged db").unwrap();
        let applied = apply_pending_restore(&dir).unwrap();
        assert!(applied);
        assert_eq!(std::fs::read(dir.join("app.db")).unwrap(), b"new staged db");
        assert!(!dir.join(ROTATED).exists(), "nothing existed to rotate");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
