use gallery_index::airlink::*;

const ROWS: &str = "1\tdev-a\t\ndev-a\tLaptop\tlinux\t1\t1\ndev-b\tDesktop\twindows\t0\t1\n";

#[test]
fn parses_status_and_devices() {
    let s = parse_status(ROWS).unwrap();
    assert_eq!(s.api_version, 1);
    assert_eq!(s.fling_target.as_deref(), Some("dev-a"));
    assert_eq!(s.devices.len(), 2);
    assert_eq!(s.devices[0], Device { id: "dev-a".into(), name: "Laptop".into(), platform: "linux".into(), online: true, takes_fling: true });
    assert!(!s.devices[1].online);
}

#[test]
fn no_airlink_is_none() {
    assert!(parse_status("").is_none());
}

#[test]
fn old_api_is_none() {
    assert!(parse_status("0\t\t\n").is_none());
}

#[test]
fn one_online_device_is_sent_to_directly() {
    let s = parse_status(ROWS).unwrap();
    assert_eq!(send_target(&s), SendTarget::Direct("dev-a".into()));
}

#[test]
fn several_online_devices_are_picked_from() {
    let s = parse_status("1\t\t\na\tA\tlinux\t1\t1\nb\tB\twindows\t1\t1\n").unwrap();
    assert_eq!(send_target(&s), SendTarget::Pick);
}

#[test]
fn none_online_still_lets_airlink_say_why() {
    // AirLink answers device_offline; the button stays (it may wake soon), and AirLink reports it
    let s = parse_status("1\t\t\na\tA\tlinux\t0\t1\n").unwrap();
    assert_eq!(send_target(&s), SendTarget::Fallback);
}

#[test]
fn a_chosen_device_is_sent_to_directly() {
    let both = parse_status("1\t\t\na\tA\tlinux\t1\t1\nb\tB\twindows\t1\t1\n").unwrap();
    assert_eq!(send_target_to(&both, Some("b")), SendTarget::Direct("b".into()));
    assert_eq!(send_target_to(&both, None), SendTarget::Pick);
    // no longer paired: as without a choice
    assert_eq!(send_target_to(&both, Some("gone")), SendTarget::Pick);
    let none = parse_status("1\t\t\na\tA\tlinux\t0\t1\nb\tB\twindows\t0\t1\n").unwrap();
    assert_eq!(send_target_to(&none, Some("b")), SendTarget::Direct("b".into()));
}

#[test]
fn a_chosen_device_offline_asks_rather_than_sending_to_another() {
    let s = parse_status(ROWS).unwrap();
    assert_eq!(send_target_to(&s, Some("dev-b")), SendTarget::Pick);
}

#[test]
fn no_paired_devices_hides_the_button() {
    let s = parse_status("1\t\t\n").unwrap();
    assert_eq!(send_target(&s), SendTarget::Hidden);
}

// id, name, files_done, files_total, bytes_done, bytes_total, state, error
#[test]
fn parses_a_running_transfer() {
    let t = parse_transfer("t1\tIMG_1.jpg\t1\t3\t500\t2000\trunning\t\n").unwrap();
    assert_eq!(t.id, "t1");
    assert_eq!(t.name, "IMG_1.jpg");
    assert_eq!((t.files_done, t.files_total), (1, 3));
    assert_eq!(t.state, TransferState::Running);
    assert_eq!(t.fraction(), Some(0.25));
    assert!(!t.is_finished());
}

#[test]
fn unknown_total_has_no_fraction() {
    let t = parse_transfer("t1\ta\t0\t1\t0\t0\tqueued\t").unwrap();
    assert_eq!(t.fraction(), None);
}

#[test]
fn failed_transfer_keeps_its_error() {
    let t = parse_transfer("t1\ta\t0\t1\t0\t10\tfailed\tdevice_offline").unwrap();
    assert_eq!(t.state, TransferState::Failed);
    assert_eq!(t.error.as_deref(), Some("device_offline"));
    assert!(t.is_finished());
}

#[test]
fn done_is_full() {
    let t = parse_transfer("t1\ta\t3\t3\t2000\t2000\tdone\t").unwrap();
    assert_eq!(t.fraction(), Some(1.0));
    assert!(t.is_finished());
}

#[test]
fn no_row_is_none() {
    assert!(parse_transfer("").is_none());
}

#[test]
fn version_two_shows_progress() {
    assert!(!parse_status("1\t\t\n").unwrap().has_progress());
    assert!(parse_status("2\t\t\n").unwrap().has_progress());
}

#[test]
fn a_paired_phone_can_be_sent_to() {
    let s = parse_status("4\t\t\nph\tPhone\tandroid\t1\t0\nlt\tLaptop\tlinux\t0\t1\n").unwrap();
    assert_eq!(s.devices.len(), 2);
    assert!(s.devices[0].is_phone());
    assert!(!s.devices[1].is_phone());
    assert_eq!(send_target(&s), SendTarget::Direct("ph".into()));
}

#[test]
fn a_queued_send_waits_for_the_other_device() {
    let q = parse_transfer("t1\ta\t0\t2\t0\t2000\tqueued\t").unwrap();
    assert!(q.awaits_approval());
    assert_eq!(q.fraction(), None);
    let r = parse_transfer("t1\ta\t0\t2\t500\t2000\trunning\t").unwrap();
    assert!(!r.awaits_approval());
    assert_eq!(r.fraction(), Some(0.25));
}
