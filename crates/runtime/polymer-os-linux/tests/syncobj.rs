#![cfg(target_os = "linux")]
use polymer_os_linux::Syncobj;
use std::{os::fd::AsFd, time::Duration};

#[test]
fn imported_timelines_share_points_and_fences() {
    let exporter = Syncobj::create().unwrap();
    let importer = Syncobj::import(exporter.export().unwrap().as_fd()).unwrap();
    assert!(!importer.wait(1, Duration::from_millis(10)).unwrap());
    exporter.signal(4).unwrap();
    assert!(importer.wait(3, Duration::ZERO).unwrap());
    assert_eq!(importer.value().unwrap(), 4);
    assert!(importer.fence(5).unwrap().is_none());
    let fence = importer.fence(4).unwrap().unwrap();
    exporter.attach(9, fence).unwrap();
    assert!(importer.wait(9, Duration::from_secs(1)).unwrap());
    assert_eq!(importer.value().unwrap(), 9);
}
