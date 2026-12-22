use super::Pages;
use crate::native::Native;
use iced_x86::{
    BlockEncoder, BlockEncoderOptions, Code, Decoder, DecoderOptions, FlowControl, Instruction,
    InstructionBlock,
};

const PATCHED: usize = 14;
const LONGEST: usize = PATCHED + 15;
const TRAMPOLINE: usize = 256;

pub(crate) struct Detour {
    target: usize,
    replacement: usize,
    trampoline: Option<usize>,
}

impl Detour {
    pub(crate) fn new(target: usize, replacement: Native) -> Self {
        Self {
            target,
            replacement: replacement as usize,
            trampoline: Self::relocate(target),
        }
    }

    pub(crate) fn enable(&self) -> bool {
        let mut patch = vec![0xFF, 0x25, 0, 0, 0, 0];
        patch.extend(self.replacement.to_le_bytes());
        self.trampoline.is_some() && unsafe { Pages::write(self.target, &patch) }
    }

    pub(crate) fn trampoline(&self) -> usize {
        self.trampoline.unwrap_or(0)
    }

    fn relocate(target: usize) -> Option<usize> {
        let code = unsafe { std::slice::from_raw_parts(target as *const u8, LONGEST) };
        let mut decoder = Decoder::with_ip(64, code, target as u64, DecoderOptions::NONE);
        let mut instructions = Vec::new();
        let mut length = 0;
        while length < PATCHED {
            let instruction = decoder.decode();
            length += instruction.len();
            let ends = !matches!(
                instruction.flow_control(),
                FlowControl::Next | FlowControl::Call | FlowControl::ConditionalBranch
            );
            if instruction.is_invalid() || (ends && length < PATCHED) {
                return None;
            }
            instructions.push(instruction);
        }
        let resume = (target + length) as u64;
        instructions.push(Instruction::with_branch(Code::Jmp_rel32_64, resume).ok()?);
        let memory = Pages::allocate(Some(target), TRAMPOLINE)?;
        let block = InstructionBlock::new(&instructions, memory as u64);
        let Some(encoded) = BlockEncoder::encode(64, block, BlockEncoderOptions::NONE)
            .ok()
            .filter(|encoded| encoded.code_buffer.len() <= TRAMPOLINE)
        else {
            unsafe { libc::munmap(memory as *mut _, TRAMPOLINE) };
            return None;
        };
        unsafe { Pages::seal(memory, &encoded.code_buffer) }.then_some(memory)
    }
}
