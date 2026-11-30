use super::*;

#[test]
fn sync_pulse_animates_for_transfer_activity_and_keeps_paused_status() {
    let idle = TransferRates::default();
    let downloading = TransferRates {
        download_bytes_per_sec: 24,
        ..idle
    };
    let uploading = TransferRates {
        upload_bytes_per_sec: 24,
        ..idle
    };
    let active = StatusTone::Connected;
    assert_eq!(idle_sync_badge(active, idle, 0).unwrap().0, IconKind::Check);
    assert_eq!(
        idle_sync_badge(active, idle, 2).unwrap().0,
        IconKind::CloudUpload
    );
    assert!(idle_sync_badge(active, downloading, 0).is_none());
    assert!(idle_sync_badge(active, uploading, 2).is_none());
    assert!(idle_sync_badge(StatusTone::Paused, downloading, 2).is_none());
}
