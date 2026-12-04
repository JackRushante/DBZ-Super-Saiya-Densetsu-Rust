//! The loot pool: the objects a battle can leave and a shop can sell (`docs/mods/tables.md`, "The loot pool"). It is every
//! object of the game and of the packs but the story's and the debug objects. This is the one place that lists them.

/// The story's objects of the game's own list: the wish card (it keeps its wishes with its entry of the item list), the
/// radar, the frog cards, the story's Gohan and the seven Dragon Balls.
pub const STORY_OBJECTS: [u8; 12] = [15, 23, 24, 26, 32, 33, 34, 35, 36, 37, 38, 39];
/// The objects of the game's own list that the story never hands out (no shop, no drop, no scene): unused entries.
pub const DEBUG_OBJECTS: [u8; 3] = [27, 30, 31];
/// The objects of the game's own list: ids 0 to 39.
pub const GAME_OBJECTS: u8 = 40;
/// The attribute bit of a story object (`tables.md`, "Attributes"): a pack's object with it is never loot.
pub const STORY_ATTRIBUTE: u8 = 0x20;

/// Whether `object` is in the loot pool. `attributes` are the pack's attribute byte for an object of `40` or more (`None`
/// when no pack gives it); an object of the game's own list does not need them.
#[must_use]
pub fn in_pool(object: u8, attributes: Option<u8>) -> bool {
    if object < GAME_OBJECTS {
        !STORY_OBJECTS.contains(&object) && !DEBUG_OBJECTS.contains(&object)
    } else {
        attributes.is_some_and(|attributes| attributes & STORY_ATTRIBUTE == 0)
    }
}

/// The objects of the game's own list that are in the pool.
pub fn original_pool() -> impl Iterator<Item = u8> {
    (0..GAME_OBJECTS).filter(|&object| in_pool(object, None))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_original_pool_is_every_object_but_the_story_and_the_debug_ones() {
        let pool: Vec<u8> = original_pool().collect();
        let expected: Vec<u8> = (0..=14).chain(16..=22).chain([25, 28, 29]).collect();
        assert_eq!(pool, expected);
        assert_eq!(pool.len() + STORY_OBJECTS.len() + DEBUG_OBJECTS.len(), 40);
    }

    #[test]
    fn a_story_or_debug_object_is_not_in_the_pool() {
        for id in STORY_OBJECTS.into_iter().chain(DEBUG_OBJECTS) {
            assert!(!in_pool(id, None), "object {id}");
        }
        assert!(in_pool(0, None) && in_pool(29, None));
    }

    #[test]
    fn a_pack_object_is_in_the_pool_unless_its_attributes_make_it_a_story_object() {
        assert!(in_pool(40, Some(0xC8)));
        assert!(in_pool(45, Some(0x00)));
        assert!(!in_pool(43, Some(0x28)), "the story bit");
        assert!(!in_pool(46, Some(0x24)));
        assert!(!in_pool(50, None), "an object no pack gives");
    }
}
