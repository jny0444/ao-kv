use std::fs;

use crate::KvStore;

fn clean(path: &str) {
    let _ = fs::remove_dir_all(path);
}

#[test]
fn test_overwrite_and_delete() {
    let path = "test_db";
    clean(path);

    let mut db = KvStore::open(path).unwrap();
    db.set(b"a", b"1").unwrap();
    db.set(b"a", b"2").unwrap();

    assert_eq!(db.get(b"a").unwrap(), Some(b"2".to_vec()));

    db.delete(b"a").unwrap();
    assert_eq!(db.get(b"a").unwrap(), None);

    clean(path);
}

#[test]
fn test_truncated_tail_recovers() {
    let path = "test_tail_db";
    clean(path);

    let mut db = KvStore::open(path).unwrap();
    db.set(b"a", b"1").unwrap();
    drop(db);

    // simulate crash-mid-write: append an incomplete record to active segment
    use std::io::Write;
    let mut f = fs::OpenOptions::new()
        .append(true)
        .open("test_tail_db/seg_000001.db")
        .unwrap();
    f.write_all(&[0u8; 5]).unwrap();
    f.sync_all().unwrap();
    drop(f);

    let mut db = KvStore::open(path).unwrap();
    assert_eq!(db.get(b"a").unwrap(), Some(b"1".to_vec()));
    clean(path);
}
