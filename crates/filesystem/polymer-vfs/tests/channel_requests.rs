use polymer_vfs::{ChannelVolume, CreateOptions, OpenOptions, VfsComponent, Volume};
use std::sync::mpsc;

#[test]
fn a_request_is_delivered_once_after_it_was_written() {
    let (sender, requests) = mpsc::channel();
    let channel = ChannelVolume::new(move |id, bytes| sender.send((id, bytes)).unwrap());
    let name = VfsComponent::new("request-7").unwrap();
    let file = channel
        .root()
        .unwrap()
        .create_file(&name, CreateOptions::default())
        .unwrap();
    let write = OpenOptions {
        write: true,
        ..Default::default()
    };
    drop(file.open(write).unwrap());
    let request = file.open(write).unwrap();
    request.truncate(0).unwrap();
    request.write(0, b"ping").unwrap();
    drop(request);
    assert_eq!(
        requests.try_iter().collect::<Vec<_>>(),
        [(7, b"ping".to_vec())]
    );
}
