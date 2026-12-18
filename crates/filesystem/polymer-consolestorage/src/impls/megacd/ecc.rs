// Ported from buram by Ian Karlsson (https://github.com/superctr/buram), MIT license.

pub(crate) const BLOCK_SIZE: usize = 64;
pub(crate) const PAYLOAD_SIZE: usize = 32;

const SUBBLOCKS: usize = 8;
const FRAME_SIZE: usize = PAYLOAD_SIZE + 4;
const RS6_LAST_DATA_BYTE: [usize; SUBBLOCKS] = [0x2d, 0x2e, 0x2f, 0x08, 0x11, 0x1a, 0x23, 0x2c];

struct ReedSolomon {
    symbols: u16,
    index_of: [u8; 256],
    alpha_to: [u8; 256],
    generator: [u8; 12],
}

impl ReedSolomon {
    const fn new(poly: u16, bits: u32, generator: [u8; 12]) -> Self {
        let symbols = (1u16 << bits) - 1;
        let mut index_of = [0; 256];
        let mut alpha_to = [0; 256];
        let mut sr = 1u16;
        let mut i = 1;
        while i <= symbols {
            index_of[sr as usize] = i as u8;
            alpha_to[i as usize] = sr as u8;
            sr <<= 1;
            if sr & (1 << bits) != 0 {
                sr ^= poly;
            }
            sr &= symbols;
            i += 1;
        }
        Self {
            symbols,
            index_of,
            alpha_to,
            generator,
        }
    }

    fn alpha(&self, exponent: u16) -> u8 {
        self.alpha_to[usize::from(exponent % self.symbols) + 1]
    }

    fn encode(&self, data: &mut [u8; SUBBLOCKS]) {
        data[6] = 0;
        data[7] = 0;
        for i in 0..6 {
            if data[i] != 0 {
                let d = u16::from(self.index_of[usize::from(data[i])]) - 1;
                data[6] ^= self.alpha(d + u16::from(self.generator[i]));
                data[7] ^= self.alpha(d + u16::from(self.generator[i + 6]));
            }
        }
    }

    fn decode(&self, data: &mut [u8; SUBBLOCKS]) {
        let mut mask = 0u8;
        let mut location = 0u8;
        for (i, &byte) in data.iter().enumerate() {
            mask ^= byte;
            if byte != 0 {
                let d = u16::from(self.index_of[usize::from(byte)]) + 6 + self.symbols - i as u16;
                location ^= self.alpha(d);
            }
        }
        if mask == 0 {
            return;
        }
        let d = (self.symbols + u16::from(self.index_of[usize::from(location)])
            - u16::from(self.index_of[usize::from(mask)]))
            % self.symbols;
        if let Some(index) = 7usize.checked_sub(usize::from(d)) {
            data[index] ^= mask;
        }
    }
}

const RS8: ReedSolomon = ReedSolomon::new(
    0x1d,
    8,
    [87, 166, 113, 75, 198, 25, 167, 114, 76, 199, 26, 1],
);
const RS6: ReedSolomon = ReedSolomon::new(3, 6, [20, 58, 56, 18, 26, 6, 59, 57, 19, 27, 7, 1]);

const CRC_TABLE: [u16; 256] = {
    let mut table = [0; 256];
    let mut i = 0;
    while i < 256 {
        let mut d = (i as u16) << 8;
        let mut bit = 0;
        while bit < 8 {
            d = (d << 1) ^ if d & 0x8000 != 0 { 0x1021 } else { 0 };
            bit += 1;
        }
        table[i] = d;
        i += 1;
    }
    table
};

pub(crate) struct BlockCode;

impl BlockCode {
    fn crc(payload: &[u8]) -> u16 {
        payload.iter().fold(0u16, |crc, byte| {
            (crc << 8) ^ CRC_TABLE[usize::from(*byte ^ (crc >> 8) as u8)]
        })
    }

    fn interleave(frame: &[u8; FRAME_SIZE]) -> [u8; BLOCK_SIZE] {
        let mut block = [0; BLOCK_SIZE];
        for (input, output) in frame
            .as_chunks::<3>()
            .0
            .iter()
            .zip(block.as_chunks_mut::<4>().0)
        {
            let mut sr = u16::from(input[0]);
            output[0] = sr as u8;
            sr = (sr << 8) | u16::from(input[1]);
            output[1] = (sr >> 2) as u8;
            sr = (sr << 8) | u16::from(input[2]);
            output[2] = (sr >> 4) as u8;
            output[3] = (sr << 2) as u8;
        }
        block
    }

    fn deinterleave(block: &[u8; BLOCK_SIZE]) -> [u8; FRAME_SIZE] {
        let mut frame = [0; FRAME_SIZE];
        for (input, output) in block
            .as_chunks::<4>()
            .0
            .iter()
            .zip(frame.as_chunks_mut::<3>().0)
        {
            let mut sr = u16::from(input[0]) << 6;
            sr = (sr & 0xff00) | u16::from(input[1]);
            output[0] = (sr >> 6) as u8;
            sr = ((sr << 6) & 0xff00) | u16::from(input[2]);
            output[1] = (sr >> 4) as u8;
            sr = ((sr << 6) & 0xff00) | u16::from(input[3]);
            output[2] = (sr >> 2) as u8;
        }
        frame
    }

    fn rs6_subblock(block: &[u8; BLOCK_SIZE], index: usize) -> [u8; SUBBLOCKS] {
        let mut subblock = [0; SUBBLOCKS];
        for i in 0..5 {
            subblock[i] = block[index + i * 9] >> 2;
        }
        subblock[5] = block[RS6_LAST_DATA_BYTE[index]] >> 2;
        subblock[6] = block[0x30 + index] >> 2;
        subblock[7] = block[0x38 + index] >> 2;
        subblock
    }

    fn set_rs6_subblock(block: &mut [u8; BLOCK_SIZE], index: usize, subblock: &[u8; SUBBLOCKS]) {
        for i in 0..5 {
            block[index + i * 9] = subblock[i] << 2;
        }
        block[RS6_LAST_DATA_BYTE[index]] = subblock[5] << 2;
        block[0x30 + index] = subblock[6] << 2;
        block[0x38 + index] = subblock[7] << 2;
    }

    fn rs8_subblock(block: &[u8; BLOCK_SIZE], index: usize) -> [u8; SUBBLOCKS] {
        let mut subblock = [0u8; SUBBLOCKS];
        for i in 0..SUBBLOCKS {
            let mut bits = block[index + i * SUBBLOCKS];
            for byte in &mut subblock {
                *byte = (*byte << 1) | (bits >> 7);
                bits <<= 1;
            }
        }
        subblock
    }

    fn set_rs8_subblock(block: &mut [u8; BLOCK_SIZE], index: usize, subblock: &[u8; SUBBLOCKS]) {
        for &byte in subblock {
            let mut bits = byte;
            for j in 0..SUBBLOCKS {
                let target = &mut block[index + j * SUBBLOCKS];
                *target = (*target << 1) | (bits >> 7);
                bits <<= 1;
            }
        }
    }

    pub(crate) fn encode(payload: &[u8; PAYLOAD_SIZE]) -> [u8; BLOCK_SIZE] {
        let crc = Self::crc(payload).to_be_bytes();
        let mut frame = [0; FRAME_SIZE];
        frame[..2].copy_from_slice(&crc);
        frame[2..2 + PAYLOAD_SIZE].copy_from_slice(payload);
        frame[2 + PAYLOAD_SIZE..].copy_from_slice(&[!crc[0], !crc[1]]);
        let mut block = Self::interleave(&frame);
        for index in 0..SUBBLOCKS {
            let mut subblock = Self::rs6_subblock(&block, index);
            RS6.encode(&mut subblock);
            Self::set_rs6_subblock(&mut block, index, &subblock);
        }
        for index in 0..SUBBLOCKS {
            let mut subblock = Self::rs8_subblock(&block, index);
            RS8.encode(&mut subblock);
            Self::set_rs8_subblock(&mut block, index, &subblock);
        }
        block
    }

    pub(crate) fn decode(block: &[u8]) -> Option<[u8; PAYLOAD_SIZE]> {
        let mut block: [u8; BLOCK_SIZE] = block.try_into().ok()?;
        for index in 0..SUBBLOCKS {
            let mut subblock = Self::rs8_subblock(&block, index);
            RS8.decode(&mut subblock);
            Self::set_rs8_subblock(&mut block, index, &subblock);
        }
        for index in 0..SUBBLOCKS {
            let mut subblock = Self::rs6_subblock(&block, index);
            RS6.decode(&mut subblock);
            Self::set_rs6_subblock(&mut block, index, &subblock);
        }
        let frame = Self::deinterleave(&block);
        let payload: [u8; PAYLOAD_SIZE] = frame[2..2 + PAYLOAD_SIZE].try_into().ok()?;
        let crc = Self::crc(&payload);
        let stored = u16::from_be_bytes([frame[0], frame[1]]);
        let inverted = !u16::from_be_bytes([frame[34], frame[35]]);
        (crc == stored || crc == inverted).then_some(payload)
    }
}
