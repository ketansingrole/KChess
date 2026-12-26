fn fingerprint(sql: &str) -> u64 {
    sql.bytes()
        .filter(|byte| *byte != b'\r')
        .fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        })
}

#[track_caller]
pub fn assert_shipped(shipped: &[u64], migrations: &[&str]) {
    let now: Vec<u64> = migrations.iter().map(|sql| fingerprint(sql)).collect();
    for (index, (shipped, now)) in shipped.iter().zip(&now).enumerate() {
        assert_eq!(
            shipped, now,
            "migration {index} changed after it shipped: undo the edit and append a new \
             migration instead (migrations are append-only)"
        );
    }
    assert!(
        shipped.len() == now.len(),
        "add the new migrations' fingerprints to SHIPPED: {:#x?}",
        &now[shipped.len().min(now.len())..]
    );
}
