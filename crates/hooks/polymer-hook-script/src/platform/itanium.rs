use std::ops::Range;

const NON_UNIQUE: usize = 1 << 63;

pub(crate) struct Image {
    pub(crate) sections: Vec<&'static [u8]>,
    pub(crate) code: Range<usize>,
}

impl Image {
    pub(crate) fn vtables(&self, type_name: &str) -> Vec<(u32, usize)> {
        let name = [type_name.as_bytes(), &[0]].concat();
        let names = self
            .sections
            .iter()
            .flat_map(|bytes| {
                bytes
                    .windows(name.len())
                    .enumerate()
                    .filter(|(_, window)| *window == name.as_slice())
                    .map(move |(offset, _)| bytes.as_ptr() as usize + offset)
            })
            .collect::<Vec<_>>();
        let infos = self
            .words()
            .flatten()
            .filter(|&&word| names.contains(&(word & !NON_UNIQUE)))
            .map(|word| word as *const usize as usize - size_of::<usize>())
            .collect::<Vec<_>>();
        self.words()
            .flat_map(|words| words.windows(3))
            .filter(|words| {
                infos.contains(&words[1])
                    && (words[0] as isize) <= 0
                    && self.code.contains(&words[2])
            })
            .map(|words| {
                (
                    (words[0] as isize).unsigned_abs() as u32,
                    &words[2] as *const usize as usize,
                )
            })
            .collect()
    }

    fn words(&self) -> impl Iterator<Item = &'static [usize]> {
        self.sections
            .iter()
            .map(|bytes| unsafe { bytes.align_to::<usize>() }.1)
    }
}
