use super::pages::Pages;
use crate::native::Native;

const PATCHED: usize = 4;
const LOAD_X16: u32 = 0x5800_0050;
const LOAD_X17: u32 = 0x5800_0051;
const LOAD: u32 = 0x5800_0040;
const BRANCH_X16: u32 = 0xD61F_0200;
const BRANCH_X17: u32 = 0xD61F_0220;
const CALL_X17: u32 = 0xD63F_0220;
const SKIP_LITERAL: u32 = 0x1400_0003;
const SKIP_JUMP: u32 = 0x1400_0005;
const LOAD_X_FROM_X17: u32 = 0xF940_0220;
const LOAD_W_FROM_X17: u32 = 0xB940_0220;

pub(crate) struct Detour {
    target: usize,
    replacement: usize,
    trampoline: Option<usize>,
}

impl Detour {
    pub(crate) fn new(target: usize, replacement: Native) -> Self {
        let mut code = Vec::new();
        for index in 0..PATCHED {
            let pc = target + index * 4;
            match Self::relocate(
                pc,
                unsafe { (pc as *const u32).read() },
                index + 1 == PATCHED,
            ) {
                Some(relocated) => code.extend(relocated),
                None => {
                    return Self {
                        target,
                        replacement: replacement as usize,
                        trampoline: None,
                    };
                }
            }
        }
        code.extend(Self::jump(LOAD_X16, BRANCH_X16, target + PATCHED * 4));
        Self {
            target,
            replacement: replacement as usize,
            trampoline: Pages::executable(&code),
        }
    }

    pub(crate) fn enable(&self) -> bool {
        let patch = Self::jump(LOAD_X16, BRANCH_X16, self.replacement);
        let bytes = patch
            .iter()
            .flat_map(|word| word.to_le_bytes())
            .collect::<Vec<_>>();
        self.trampoline.is_some() && unsafe { Pages::write(self.target, &bytes) }
    }

    pub(crate) fn trampoline(&self) -> usize {
        self.trampoline.unwrap_or(0)
    }

    fn jump(load: u32, branch: u32, address: usize) -> [u32; 4] {
        [load, branch, address as u32, (address >> 32) as u32]
    }

    fn loaded(load: u32, value: usize) -> [u32; 4] {
        [load, SKIP_LITERAL, value as u32, (value >> 32) as u32]
    }

    fn signed(value: u32, bits: u32) -> isize {
        ((value << (32 - bits)) as i32 >> (32 - bits)) as isize
    }

    fn relocate(pc: usize, instruction: u32, last: bool) -> Option<Vec<u32>> {
        let literal = pc.wrapping_add_signed(Self::signed(instruction >> 5 & 0x7_FFFF, 19) * 4);
        let page = Self::signed(
            (instruction >> 5 & 0x7_FFFF) << 2 | instruction >> 29 & 3,
            21,
        );
        let register = instruction & 0x1F;
        if let Some(code) = Self::conditional(pc, instruction) {
            return Some(code);
        }
        match instruction {
            i if i & 0xFC00_0000 == 0x1400_0000 && last => {
                let target = pc.wrapping_add_signed(Self::signed(i & 0x3FF_FFFF, 26) * 4);
                Some(Self::jump(LOAD_X17, BRANCH_X17, target).to_vec())
            }
            i if i & 0xFC00_0000 == 0x9400_0000 => {
                let target = pc.wrapping_add_signed(Self::signed(i & 0x3FF_FFFF, 26) * 4);
                Some([&Self::loaded(LOAD_X17, target)[..], &[CALL_X17]].concat())
            }
            i if i & 0x9F00_0000 == 0x1000_0000 => {
                Some(Self::loaded(LOAD | register, pc.wrapping_add_signed(page)).to_vec())
            }
            i if i & 0x9F00_0000 == 0x9000_0000 => {
                let address = (pc & !0xFFF).wrapping_add_signed(page << 12);
                Some(Self::loaded(LOAD | register, address).to_vec())
            }
            i if i & 0xBF00_0000 == 0x1800_0000 => {
                let load = if i & 0x4000_0000 == 0 {
                    LOAD_W_FROM_X17
                } else {
                    LOAD_X_FROM_X17
                };
                Some([&Self::loaded(LOAD_X17, literal)[..], &[load | register]].concat())
            }
            i if Self::unmovable(i, last) => None,
            i => Some(vec![i]),
        }
    }

    fn conditional(pc: usize, instruction: u32) -> Option<Vec<u32>> {
        let (field, bits) = match instruction {
            i if i & 0xFF00_0010 == 0x5400_0000 || i & 0x7E00_0000 == 0x3400_0000 => (0x7_FFFF, 19),
            i if i & 0x7E00_0000 == 0x3600_0000 => (0x3FFF, 14),
            _ => return None,
        };
        let target = pc.wrapping_add_signed(Self::signed(instruction >> 5 & field, bits) * 4);
        let taken = instruction & !(field << 5) | 2 << 5;
        Some(
            [
                &[taken, SKIP_JUMP][..],
                &Self::jump(LOAD_X17, BRANCH_X17, target),
            ]
            .concat(),
        )
    }

    fn unmovable(instruction: u32, last: bool) -> bool {
        let branch = instruction & 0x7C00_0000 == 0x1400_0000;
        let literal = instruction & 0x3B00_0000 == 0x1800_0000;
        let returns = instruction & 0xFE00_0000 == 0xD600_0000 && !last;
        branch || literal || returns
    }
}
