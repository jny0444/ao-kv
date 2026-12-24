use std::fs;

use crate::KvStore;

#[test]
fn test_overwrite_and_delete() {
    let path = "test.db";

    let _ = fs::remove_file(path);
    let mut db = KvStore::open(path).unwrap();
    db.set(b"a", b"1").unwrap();
    db.set(b"a", b"2").unwrap();

    assert_eq!(db.get(b"a").unwrap(), Some(b"2".to_vec()));

    db.delete(b"a").unwrap();
    assert_eq!(db.get(b"a").unwrap(), None);

    let _ = fs::remove_file(path);
}
