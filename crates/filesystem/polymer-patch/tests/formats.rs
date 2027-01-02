use polymer_patch::{Format, PatchOverlay};
use std::io::Cursor;

fn read(source: &[u8], data: &[u8]) -> Result<Vec<u8>, polymer_patch::Error> {
    let view = PatchOverlay::from_reader(Cursor::new(source.to_vec()), vec![Format::parse(data)?])?;
    let mut output = Vec::new();
    view.visit(0, view.size(), |part| output.extend_from_slice(part))?;
    Ok(output)
}

#[test]
fn sparse_growth_and_layered_reads_beyond_one_gib() {
    let mut bytes = b"IPS32".to_vec();
    let offset = (1u32 << 30) + 10;
    bytes.extend_from_slice(&offset.to_be_bytes());
    bytes.extend_from_slice(b"\0\x03xyzEEOF");
    let mut view =
        PatchOverlay::from_reader(Cursor::new(*b"abc"), vec![Format::parse(&bytes).unwrap()])
            .unwrap();
    bytes[5..9].copy_from_slice(&(offset + 1).to_be_bytes());
    bytes[11..14].copy_from_slice(b"123");
    view.push(Format::parse(&bytes).unwrap()).unwrap();
    let mut buf = [0xff; 8];
    assert_eq!(view.read_at(u64::from(offset) - 2, &mut buf).unwrap(), 6);
    assert_eq!(&buf, b"\0\0x123\xff\xff");
    assert_eq!(view.read_at(0, &mut buf).unwrap(), 8);
    assert_eq!(&buf, b"abc\0\0\0\0\0");
}

#[test]
fn independent_delta_vectors_and_overlapping_records() {
    for data in [
        &UPS[..],
        b"PATCH\0\0\x01\0\x01xEOF",
        b"IPS32\0\0\0\x01\0\0\0\x01xEEOF",
        b"\xd6\xc3\xc4\0\0\0\x09\x03\0\x03\x01\0axc\x04",
    ] {
        assert_eq!(read(b"abc", data).unwrap(), b"axc");
        assert!(Format::parse(&data[..data.len() - 1]).is_err());
    }
    let mut p = b"APS10".to_vec();
    p.resize(57, 0);
    p.extend_from_slice(b"\x04\0\0\0\x01\0\0\0\0x\x03\x02\0\0\0\x01y");
    assert_eq!(read(b"abc", &p).unwrap(), b"axyx");
}

#[test]
fn undo_data_and_checksums_are_not_forward_edits() {
    let mut p = b"PPF30\x02".to_vec();
    p.resize(56, 0);
    p.extend_from_slice(b"\0\0\x01\0\x01\0\0\0\0\0\0\0\x01xb");
    assert_eq!(read(b"abc", &p).unwrap(), b"axc");
    p.pop();
    assert!(Format::parse(&p).is_err());
    let mut gba = b"APS1\x03\0\0\0\x03\0\0\0\0\0\0\0".to_vec();
    gba.extend_from_slice(&CRCS);
    gba.extend_from_slice(&[0, 0x1a, 0]);
    gba.resize(65536 + 20, 0);
    assert_eq!(read(b"abc", &gba).unwrap(), b"axc");
    assert!(read(b"abe", &gba).is_err());
}
const UPS: [u8; 21] = [
    85, 80, 83, 49, 131, 131, 129, 26, 0, 194, 65, 36, 53, 25, 187, 9, 133, 177, 134, 33, 29,
];
const CRCS: [u8; 4] = [240, 10, 139, 185];

#[test]
fn random_reads_across_overlapping_disc_edits() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("track.bin");
    std::fs::write(&file, b"0123456789").unwrap();
    let patches = [
        b"PATCH\0\0\x01\0\0\0\x06!EOF".as_slice(),
        b"PATCH\0\0\x02\0\x04bcdeEOF",
        b"PATCH\0\0\x03\0\x02XYEOF",
    ]
    .into_iter()
    .map(|v| Format::parse(v).unwrap())
    .collect();
    let view = polymer_patch::PatchOverlay::open(&file, patches).unwrap();
    let expected = b"0!bXYe!789";
    for offset in 0..=10 {
        for n in 0..=11 {
            let mut buf = vec![0; n];
            let read = view.read_at(offset as u64, &mut buf).unwrap();
            assert_eq!(&buf[..read], &expected[offset..(offset + n).min(10)]);
        }
    }
    assert_eq!(std::fs::read(&file).unwrap(), b"0123456789");
}

#[test]
fn streamed_windows_read_from_sparse_sources() {
    use std::io::{Seek, SeekFrom, Write};
    let mut input = tempfile::tempfile().unwrap();
    input.seek(SeekFrom::Start(1024 * 1024 * 1024)).unwrap();
    input.write_all(b"abc").unwrap();
    let patch = Format::parse(
        b"\xd6\xc3\xc4\0\0\x01\x03\x84\x80\x80\x80\x00\x08\x03\0\0\x02\x01\x13\x03\0",
    )
    .unwrap();
    let overlay = polymer_patch::PatchOverlay::from_reader(input, vec![patch]).unwrap();
    let mut out = [0; 4];
    assert_eq!(overlay.read_at(0, &mut out).unwrap(), 3);
    assert_eq!(&out[..3], b"abc");
}

#[test]
fn ppf_disc_checks_reject_wrong_revisions_before_editing() {
    let mut source = vec![7u8; 0xa000];
    let mut v1 = b"PPF10\0".to_vec();
    v1.resize(56, 0);
    let mut v2 = b"PPF20\x01".to_vec();
    v2.resize(56, 0);
    v2.extend_from_slice(&(source.len() as u32).to_le_bytes());
    v2.extend_from_slice(&source[0x9320..0x9720]);
    for data in [&mut v1, &mut v2] {
        data.extend_from_slice(b"\x02\0\0\0\x02AB");
        assert_eq!(&read(&source, data).unwrap()[..5], b"\x07\x07AB\x07");
    }
    source[0x9320] = 9;
    assert!(read(&source, &v2).is_err());
}

#[test]
fn ips_growth_and_truncation_limit_random_reads() {
    for (ips, expected) in [
        (
            b"PATCH\0\0\x07\0\x02xyEOF".as_slice(),
            b"\0\0\0\0\0\0\0xy".as_slice(),
        ),
        (b"PATCHEOF\0\0\x04", &[0; 4]),
    ] {
        let patch = Format::parse(ips).unwrap();
        let view =
            polymer_patch::PatchOverlay::from_reader(std::io::Cursor::new([0; 8]), vec![patch])
                .unwrap();
        let mut out = [9; 12];
        let n = view.read_at(0, &mut out).unwrap();
        assert_eq!(&out[..n], expected);
    }
}
