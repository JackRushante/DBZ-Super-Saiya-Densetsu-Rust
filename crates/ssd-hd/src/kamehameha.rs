//! The Enhanced picture's Kamehameha is blue, as in the anime: the game itself draws it white with a rim that pulses
//! between yellow, orange and red. While its animation plays, the rim's colours of the beam's palettes have red and blue
//! swapped, so the pulse goes through cyan and blue. Only these colours, only in the palettes the beam is drawn with
//! (the second and third backgrounds' and the effects' object palette) and only during this attack: Classic, the
//! other beams and the rest of the picture are as the game draws them.

use ssd_oracle::FrameLog;

/// The rim's colours (BGR, five bits each).
const RIM: [u16; 6] = [0x02BF, 0x017F, 0x00DF, 0x0019, 0x0BBF, 0x023F];

/// Whether CGRAM entry `at` holds a colour of a beam: the palettes of BG2 and BG3 in mode 0 and the object palette 7, in
/// each group of four colours the last two.
fn of_a_beam(at: usize) -> bool {
    ((32..96).contains(&at) || (240..256).contains(&at)) && at % 4 >= 2
}

fn blue(at: usize, colour: u16) -> u16 {
    if !of_a_beam(at) || !RIM.contains(&colour) {
        return colour;
    }
    (colour & 0x03E0) | (colour & 0x001F) << 10 | (colour >> 10 & 0x001F)
}

/// `log` with the beam's rim blue.
pub(crate) fn blue_beam(log: &FrameLog) -> FrameLog {
    let mut log = log.clone();
    for (at, colour) in log.cgram_start.iter_mut().enumerate() {
        *colour = blue(at, *colour);
    }
    for write in &mut log.cgram_writes {
        write.value = blue(usize::from(write.index), write.value);
    }
    log
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_rim_of_the_beams_palettes_turns_blue() {
        // The red and the yellow of the rim, where a beam is drawn
        assert_eq!(blue(66, 0x00DF), 0x7CC0);
        assert_eq!(blue(243, 0x02BF), 0x7EA0);
        // The white core, and the same colours in the first background's, the fourth's and a fighter's palette
        assert_eq!(blue(65, 0x7FFF), 0x7FFF);
        for at in [2, 98, 130, 226] {
            assert_eq!(blue(at, 0x00DF), 0x00DF, "entry {at}");
        }
        // Another colour in a beam's place (a purple beam)
        assert_eq!(blue(66, 0x7515), 0x7515);
    }
}
