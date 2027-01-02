use polymer_patch::{Format, PatchOverlay};

const PATCH: &[u8] = &[
    66, 80, 83, 49, 136, 138, 128, 132, 133, 120, 121, 143, 132, 134, 140, 28, 182, 220, 104, 106,
    246, 244, 69, 246, 136, 224, 175,
];

#[test]
fn overlapping_target_copy_and_relative_source_copy() {
    let patch = Format::parse(PATCH).unwrap();
    assert!(PatchOverlay::from_reader(std::io::Cursor::new(*b"ABCDEFGA"), vec![patch]).is_err());
    let overlay = polymer_patch::PatchOverlay::from_reader(
        std::io::Cursor::new(*b"ABCDEFGH"),
        vec![Format::parse(PATCH).unwrap()],
    )
    .unwrap();
    for start in 0..=10 {
        let mut buf = [0; 5];
        let count = overlay.read_at(start, &mut buf).unwrap();
        assert_eq!(
            &buf[..count],
            &b"ABxyxyxyGH"[start as usize..start as usize + count]
        );
    }
}

#[test]
fn rejects_truncation_and_corrupt_patch_or_output() {
    for end in 0..PATCH.len() {
        assert!(Format::parse(&PATCH[..end]).is_err());
    }
    let mut corrupt = PATCH.to_vec();
    corrupt[9] ^= 1;
    assert!(Format::parse(&corrupt).is_err());
    let wrong_output = Format::parse(&[
        66, 80, 83, 49, 136, 138, 128, 132, 133, 120, 121, 143, 132, 134, 138, 28, 182, 220, 104,
        106, 246, 244, 69, 124, 241, 250, 220,
    ])
    .unwrap();
    assert!(
        PatchOverlay::from_reader(std::io::Cursor::new(*b"ABCDEFGH"), vec![wrong_output]).is_err()
    );
}
