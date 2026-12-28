use sergi_index::konrul::*;

/// A status of `api` with these devices: (id, platform, online).
fn status(api: u32, devices: &[(&str, &str, bool)]) -> KonrulStatus {
    let devices = devices
        .iter()
        .map(|&(id, platform, online)| Device { id: id.into(), name: id.to_uppercase(), platform: platform.into(), online, takes_fling: true })
        .collect();
    KonrulStatus { api_version: api, fling_target: None, devices }
}

fn transfer(files: (u32, u32), bytes: (u64, u64), state: TransferState, error: Option<&str>) -> Transfer {
    Transfer { id: "t1".into(), name: "a".into(), files_done: files.0, files_total: files.1, bytes_done: bytes.0, bytes_total: bytes.1, state, error: error.map(String::from) }
}

#[test]
fn one_online_device_is_sent_to_directly() {
    let s = status(1, &[("dev-a", "linux", true), ("dev-b", "windows", false)]);
    assert_eq!(send_target(&s), SendTarget::Direct("dev-a".into()));
}

#[test]
fn several_online_devices_are_picked_from() {
    let s = status(1, &[("a", "linux", true), ("b", "windows", true)]);
    assert_eq!(send_target(&s), SendTarget::Pick);
}

#[test]
fn none_online_still_lets_konrul_say_why() {
    // Konrul answers device_offline; the button stays (it may wake soon), and Konrul reports it
    let s = status(1, &[("a", "linux", false)]);
    assert_eq!(send_target(&s), SendTarget::Fallback);
}

#[test]
fn a_chosen_device_is_sent_to_directly() {
    let both = status(1, &[("a", "linux", true), ("b", "windows", true)]);
    assert_eq!(send_target_to(&both, Some("b")), SendTarget::Direct("b".into()));
    assert_eq!(send_target_to(&both, None), SendTarget::Pick);
    // no longer paired: as without a choice
    assert_eq!(send_target_to(&both, Some("gone")), SendTarget::Pick);
    let none = status(1, &[("a", "linux", false), ("b", "windows", false)]);
    assert_eq!(send_target_to(&none, Some("b")), SendTarget::Direct("b".into()));
}

#[test]
fn a_chosen_device_offline_asks_rather_than_sending_to_another() {
    let s = status(1, &[("dev-a", "linux", true), ("dev-b", "windows", false)]);
    assert_eq!(send_target_to(&s, Some("dev-b")), SendTarget::Pick);
}

#[test]
fn no_paired_devices_hides_the_button() {
    assert_eq!(send_target(&status(1, &[])), SendTarget::Hidden);
}

#[test]
fn a_running_transfer_tells_how_far_it_is() {
    let t = transfer((1, 3), (500, 2000), TransferState::Running, None);
    assert_eq!(t.fraction(), Some(0.25));
    assert!(!t.is_finished());
}

#[test]
fn unknown_total_has_no_fraction() {
    assert_eq!(transfer((0, 1), (0, 0), TransferState::Queued, None).fraction(), None);
}

#[test]
fn failed_transfer_is_finished() {
    let t = transfer((0, 1), (0, 10), TransferState::Failed, Some("device_offline"));
    assert!(t.is_finished());
}

#[test]
fn done_is_full() {
    let t = transfer((3, 3), (2000, 2000), TransferState::Done, None);
    assert_eq!(t.fraction(), Some(1.0));
    assert!(t.is_finished());
}

#[test]
fn version_two_shows_progress() {
    assert!(!status(1, &[]).has_progress());
    assert!(status(2, &[]).has_progress());
}

#[test]
fn a_paired_phone_can_be_sent_to() {
    let s = status(4, &[("ph", "android", true), ("lt", "linux", false)]);
    assert!(s.devices[0].is_phone());
    assert!(!s.devices[1].is_phone());
    assert_eq!(send_target(&s), SendTarget::Direct("ph".into()));
}

#[test]
fn a_queued_send_waits_for_the_other_device() {
    let q = transfer((0, 2), (0, 2000), TransferState::Queued, None);
    assert!(q.awaits_approval());
    assert_eq!(q.fraction(), None);
    let r = transfer((0, 2), (500, 2000), TransferState::Running, None);
    assert!(!r.awaits_approval());
    assert_eq!(r.fraction(), Some(0.25));
}
