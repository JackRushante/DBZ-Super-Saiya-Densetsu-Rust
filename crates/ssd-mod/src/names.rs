//! The names a pack writes that become paths on the player's disk: a pack is a file anyone can make, so each is checked
//! before it is joined to a folder.

use crate::manifest::valid_id;

/// Whether `name` is a path that stays inside the folder it is joined to: relative, with no `..`, no drive or stream
/// (`:`) and no NUL. Both separators count, whatever the system.
#[must_use]
pub fn safe_relative(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with(['/', '\\'])
        && !name.contains([':', '\0'])
        && name.split(['/', '\\']).all(|part| part != "..")
}

/// Whether the pack id `id` ([`valid_id`]) can also name a file and a folder: it does not start or end with a dot, has no
/// `..`, and is not a device name of Windows.
#[must_use]
pub fn safe_id(id: &str) -> bool {
    let stem = id.split('.').next().unwrap_or_default();
    let device = matches!(stem, "con" | "prn" | "aux" | "nul")
        || (stem.len() == 4
            && (stem.starts_with("com") || stem.starts_with("lpt"))
            && stem.ends_with(|c: char| c.is_ascii_digit()));
    valid_id(id) && !id.starts_with('.') && !id.ends_with('.') && !id.contains("..") && !device
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_that_leaves_its_folder_is_not_safe() {
        for good in ["a.png", "art/hd/maps/64/t{x}_{y}.webp", "art\\a.png", "a..b.png"] {
            assert!(safe_relative(good), "{good:?}");
        }
        for bad in
            ["", "..", "../a", "a/../../b", "a\\..\\b", "/etc/a", "\\\\host\\a", "C:\\a", "a:b"]
        {
            assert!(!safe_relative(bad), "{bad:?}");
        }
        assert!(safe_id("story.trunks"));
        for bad in ["...", ".abc", "abc.", "a..b", "con", "nul.pack", "com1.x", "a/b/c", "../x"] {
            assert!(!safe_id(bad), "{bad:?}");
        }
    }
}
