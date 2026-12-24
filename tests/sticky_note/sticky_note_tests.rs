use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use plugins_db::PluginsDb;
use sticky_note::{StickyNote, StickyNoteService};

fn temp_db_path(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock valid")
        .as_nanos();
    std::env::temp_dir()
        .join(format!("winnotch_sticky_db_{label}_{nanos}"))
        .join("plugins.db")
}

fn cleanup(path: &Path) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::remove_dir_all(parent);
    }
}

#[test]
fn add_trims_rejects_blank_and_prepends() {
    let service = StickyNoteService::open_in_memory().expect("open in-memory service");
    assert!(service.add("   \t\n  ").expect("blank add").is_none());
    assert!(service.list().expect("list").is_empty());

    let first = service
        .add("  第一条待办  ")
        .expect("add first")
        .expect("non-empty");
    let second = service
        .add("第二条待办")
        .expect("add second")
        .expect("non-empty");

    let notes = service.list().expect("list");
    assert_eq!(first.text(), "第一条待办");
    assert!(!first.pinned());
    assert_eq!(notes.len(), 2);
    assert_eq!(notes[0].id(), second.id());
    assert_eq!(notes[1].id(), first.id());
    assert_ne!(first.id(), second.id());

    let (count, bytes) = service.usage().expect("usage");
    assert_eq!(count, 2);
    assert!(bytes > 0);
}

#[test]
fn pin_is_mutually_exclusive_and_unpin_keeps_note() {
    let service = StickyNoteService::open_in_memory().expect("open service");
    let a = service.add("待办 A").expect("add a").expect("note a");
    let b = service.add("待办 B").expect("add b").expect("note b");

    assert!(!service.pin("missing").expect("missing pin"));
    assert!(service.pin(a.id()).expect("pin a"));
    assert!(!service.pin(a.id()).expect("re-pin a no-op"));
    assert_eq!(
        service
            .active_pinned()
            .expect("active")
            .as_ref()
            .map(StickyNote::id),
        Some(a.id())
    );

    assert!(service.pin(b.id()).expect("pin b replaces a"));
    assert_eq!(
        service
            .active_pinned()
            .expect("active")
            .as_ref()
            .map(StickyNote::id),
        Some(b.id())
    );
    assert_eq!(
        service
            .list()
            .expect("list")
            .iter()
            .filter(|note| note.pinned())
            .count(),
        1
    );

    assert!(!service.unpin(a.id()).expect("unpin non-pinned a"));
    assert!(service.unpin(b.id()).expect("unpin b"));
    assert!(service.active_pinned().expect("active").is_none());
    assert_eq!(service.list().expect("list").len(), 2);

    assert!(service.pin(a.id()).expect("pin a again"));
    assert!(service.unpin_active().expect("unpin active"));
    assert!(!service.unpin_active().expect("unpin active no-op"));
    assert!(service.active_pinned().expect("active").is_none());
    assert_eq!(service.list().expect("list").len(), 2);
}

#[test]
fn delete_and_clear_update_active_pin_and_usage() {
    let service = StickyNoteService::open_in_memory().expect("open service");
    let a = service.add("待办 A").expect("add a").expect("note a");
    let b = service.add("待办 B").expect("add b").expect("note b");
    service.pin(a.id()).expect("pin a");

    assert!(!service.delete("unknown").expect("delete unknown"));
    assert!(service.delete(a.id()).expect("delete pinned a"));
    assert!(service.active_pinned().expect("active").is_none());
    let notes = service.list().expect("list");
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].id(), b.id());

    assert_eq!(service.clear().expect("clear"), 1);
    assert_eq!(service.clear().expect("clear empty"), 0);
    assert_eq!(service.usage().expect("usage after clear"), (0, 0));
}

#[test]
fn sqlite_persistence_round_trips_and_normalizes_duplicate_pins() {
    let path = temp_db_path("persist");
    {
        let service = StickyNoteService::open(&path).expect("open service");
        let first = service.add("写周报").expect("add").expect("note");
        let second = service.add("喝水").expect("add").expect("note");
        service.pin(first.id()).expect("pin first");
        assert_eq!(
            service
                .active_pinned()
                .expect("read pinned")
                .map(|n| n.id().to_owned()),
            Some(first.id().to_owned())
        );
        assert_eq!(service.list().expect("list").len(), 2);
        assert_ne!(first.id(), second.id());
    }

    let reloaded = StickyNoteService::open(&path).expect("reload service");
    let notes = reloaded.list().expect("list");
    assert_eq!(notes.len(), 2);
    assert_eq!(notes[0].text(), "喝水");
    assert_eq!(notes[1].text(), "写周报");
    assert!(notes[1].pinned());
    assert_eq!(
        reloaded
            .active_pinned()
            .expect("active")
            .as_ref()
            .map(StickyNote::text),
        Some("写周报")
    );

    let db = PluginsDb::open(&path).expect("reopen shared db");
    db.with_conn(|conn| {
        conn.execute("UPDATE sticky_notes SET pinned = 1", [])?;
        Ok::<_, plugins_db::PluginsDbError>(())
    })
    .expect("force duplicate pins");

    let normalized = StickyNoteService::open_shared(db).expect("normalize pins");
    let norm_notes = normalized.list().expect("list");
    assert_eq!(norm_notes.iter().filter(|note| note.pinned()).count(), 1);
    assert_eq!(
        normalized
            .active_pinned()
            .expect("active")
            .as_ref()
            .map(StickyNote::text),
        Some("喝水")
    );
    cleanup(&path);
}
