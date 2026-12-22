//! The sizes a Vorbis file's headers name, checked before the decoder sees them: it asks for that much memory as it
//! reads, and memory that is not there ends the game with no error to catch. A music pack is a file anyone can make.

use std::io::Read;

/// The most the three headers may hold together (a comment header with a cover picture is a few megabytes).
const MAX_HEADERS: usize = 16 << 20;
/// The most values all the codebooks of a file may unpack to (a real file has some tens of thousands).
const MAX_VALUES: u64 = 1 << 22;

/// Whether the headers of the Ogg Vorbis stream `file` name no more than it holds.
pub fn headers(file: impl Read) -> Result<(), String> {
    let [_, comment, setup] = packets(file).ok_or("its headers cannot be read")?;
    comments(&comment).ok_or("its comment header names more than it holds")?;
    codebooks(&setup).ok_or("its setup header asks for too much")?;
    Ok(())
}

/// The first three packets of the first stream of `file`.
fn packets(mut file: impl Read) -> Option<[Vec<u8>; 3]> {
    let mut done = Vec::new();
    let mut open = Vec::new();
    let mut held = 0;
    let mut stream = None;
    loop {
        let mut head = [0; 27];
        file.read_exact(&mut head).ok()?;
        if &head[..4] != b"OggS" {
            return None;
        }
        let mut lacing = vec![0; usize::from(head[26])];
        file.read_exact(&mut lacing).ok()?;
        let mut body = vec![0; lacing.iter().map(|&n| usize::from(n)).sum()];
        file.read_exact(&mut body).ok()?;
        held += body.len() + lacing.len() + head.len();
        if held > MAX_HEADERS {
            return None;
        }
        if *stream.get_or_insert_with(|| head[14..18].to_vec()) != head[14..18] {
            continue;
        }
        let mut at = 0;
        for segment in lacing {
            let segment = usize::from(segment);
            open.extend_from_slice(&body[at..at + segment]);
            at += segment;
            if segment < 255 {
                done.push(std::mem::take(&mut open));
                if done.len() == 3 {
                    return done.try_into().ok();
                }
            }
        }
    }
}

/// The comment header: the vendor's name and each comment, by their lengths.
fn comments(packet: &[u8]) -> Option<()> {
    let mut rest = packet.strip_prefix(b"\x03vorbis")?;
    let number = |rest: &mut &[u8]| {
        let (bytes, more) = rest.split_first_chunk::<4>()?;
        *rest = more;
        usize::try_from(u32::from_le_bytes(*bytes)).ok()
    };
    let text = |rest: &mut &[u8]| {
        let length = number(rest)?;
        *rest = rest.get(length..)?;
        Some(())
    };
    text(&mut rest)?;
    let count = number(&mut rest)?;
    // Each comment has four bytes of length at least.
    if count > rest.len() / 4 {
        return None;
    }
    (0..count).try_for_each(|_| text(&mut rest))
}

/// The bits of a packet, low bits first.
struct Bits<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Bits<'_> {
    fn read(&mut self, count: u32) -> Option<u64> {
        let mut value = 0;
        for i in 0..count {
            let byte = self.bytes.get(self.at / 8)?;
            value |= u64::from(byte >> (self.at % 8) & 1) << i;
            self.at += 1;
        }
        Some(value)
    }
}

/// The codebooks, which open the setup header: the decoder makes `entries x dimensions` values of each.
fn codebooks(packet: &[u8]) -> Option<()> {
    let bits = &mut Bits { bytes: packet.strip_prefix(b"\x05vorbis")?, at: 0 };
    let mut values = 0_u64;
    for _ in 0..=bits.read(8)? {
        if bits.read(24)? != 0x56_4342 {
            return None;
        }
        let dimensions = bits.read(16)?;
        let entries = bits.read(24)?;
        if entries > MAX_VALUES {
            return None;
        }
        if bits.read(1)? == 0 {
            let sparse = bits.read(1)? == 1;
            for _ in 0..entries {
                if !sparse || bits.read(1)? == 1 {
                    bits.read(5)?;
                }
            }
        } else {
            bits.read(5)?;
            let mut entry = 0;
            while entry < entries {
                entry += bits.read((entries - entry).bit_width())?;
            }
        }
        let lookup = bits.read(4)?;
        if lookup == 0 {
            continue;
        }
        values += entries * dimensions;
        if lookup > 2 || dimensions == 0 || values > MAX_VALUES {
            return None;
        }
        bits.read(32)?;
        bits.read(32)?;
        let width = bits.read(4)? as u32 + 1;
        bits.read(1)?;
        let count = if lookup == 2 {
            entries * dimensions
        } else {
            // The largest number whose `dimensions`th power is no more than `entries`.
            let fits =
                |n: u64| n.checked_pow(dimensions as u32).is_some_and(|power| power <= entries);
            (1..=entries).take_while(|&n| fits(n)).last().unwrap_or(0)
        };
        for _ in 0..count {
            bits.read(width)?;
        }
    }
    Some(())
}
