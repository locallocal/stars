use super::*;
#[test]
fn pairing_is_expiring_limited_one_use_and_revocable() -> Result<()> {
    let db = Store::memory()?;
    init(&db)?;
    let mut a = Access::default();
    assert!(a.issue().is_err());
    a.active = true;
    let code = a.issue()?;
    let token = a.exchange(&db, &code, "mobile")?;
    assert!(a.exchange(&db, &code, "client 2").is_err());
    let id = a.authorize(&db, &token)?;
    assert!(a.authorize(&db, &"0".repeat(64)).is_err());
    db.0.execute("DELETE FROM paired_client WHERE id=?1", [id])?;
    assert!(a.authorize(&db, &token).is_err());
    let code = a.issue()?;
    a.pin.as_mut().unwrap().until = Instant::now() - Duration::from_secs(1);
    assert!(a.exchange(&db, &code, "expired").is_err());
    let code = a.issue()?;
    for _ in 0..5 {
        assert!(a.exchange(&db, "invalid", "wrong").is_err());
    }
    assert!(a.exchange(&db, &code, "locked").is_err());
    Ok(())
}
#[test]
fn refuses_external_http() {
    let (tx, _) = mpsc::sync_channel(1);
    assert!(http::listen("0.0.0.0:0".parse().unwrap(), Default::default(), tx).is_err());
}
