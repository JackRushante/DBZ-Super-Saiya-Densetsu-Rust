//! The use of an item as the HD draws it: what the original asks or says after the Use, read from its state. The original
//! runs its own screen under the HD's one and takes the player's buttons (`driver`), so its effects, its refusals and
//! its cursors are the game's; nothing here writes anything.
//!
//! The steps of the Item screen are in `docs/re/data/menus.md` ("The use of an item, step by step"). Porunga's wishes
//! and the Dragon Radar have screens of their own and are not followed here.

use super::{ITEMS_CHOICE_STEP, ITEMS_DROP_STEP, ITEMS_LIST_STEP, MenuProbe, PORUNGA};
use super::{SCREEN_BATTLE_EFFECT, SCREEN_ITEMS, STATE_OPEN};
use crate::data as d;
use ssd_menus::screens::{Foe, UsePhase, UseView};

/// The Launch card, and the object the original turns it into when it fails (one use in four, `01:8C63`). The second
/// has no name and no help of its own (its rows of the tables are broken), so the HD goes on showing the card.
const LAUNCH: u8 = 9;
const LAUNCH_FAILED: u8 = 27;
/// The Dragon Radar's object.
const RADAR: u8 = 23;
/// The two Scouters. Using one puts it on (it leaves the bag), and it reads an enemy as the next battles open
/// (`01:E615`).
const SCOUTERS: [u8; 2] = [16, 17];
/// What the HD says for the original's "Scouter used".
const SCOUTER_ON: &str = "Scouter on: it reads enemies in battle.";
/// The steps after a use in which the original refuses: the object is not usable, or the fighter is at the maximum.
const REFUSED_STEP: u8 = 8;
const MAXIMUM_STEP: u8 = 10;
/// `field_state` in a battle that takes presses, and while the original's scene of a use runs (Escape).
const STATE_BATTLE: u8 = 2;
const STATE_SCENE: u8 = 5;

/// The objects whose effect asks for an enemy (Paralyze and Yajirobe): the effect's step is at most 1 while it asks.
const ON_AN_ENEMY: [u8; 2] = [7, 18];
const ASKING_STEP: u8 = 1;
/// The enemy slot of each place of the original's enemy list, which is the screen's from the left (`01:9CF2`): its
/// cursor holds a place.
const PLACES: [u32; 5] = [3, 1, 0, 2, 4];
/// The five enemy records.
const ENEMY_RECORDS: u32 = 0x7E_0E00;
/// An enemy record: its size, the unit id, HP and maximum HP, and the flag of a slot that fights.
const ENEMY_SIZE: u32 = 0x20;
const ENEMY_UNIT: u32 = 1;
const ENEMY_HP: u32 = 3;
const ENEMY_MAX_HP: u32 = 10;
const FIGHTS: u8 = 0x40;

/// Whether the HD draws the use of `object` itself.
#[must_use]
pub fn mirrored(object: u8) -> bool {
    object != PORUNGA && object != RADAR
}

/// The object the HD names while the original uses `object`.
fn shown_as(object: u8) -> u8 {
    if object == LAUNCH_FAILED { LAUNCH } else { object }
}

impl MenuProbe<'_> {
    /// What the original does with the object in use, when its screen is one of a use. `shown` says the HD's screen of
    /// the use is up already: only then do the original's scene (`field_state` 5) and the frames between two of its
    /// steps count, since a menu byte left over from before may look like them otherwise.
    #[must_use]
    pub fn item_use(&self, shown: bool) -> Option<UsePhase> {
        let object = self.byte(d::MENU_ITEM_ID)?;
        let label = self.object_label(shown_as(object))?;
        if !mirrored(object) {
            return None;
        }
        let used = || {
            UsePhase::Message(if object == LAUNCH_FAILED {
                self.labels.launch_failed.clone()
            } else if SCOUTERS.contains(&object) {
                SCOUTER_ON.to_owned()
            } else {
                format!("{} used.", label.name)
            })
        };
        let state = self.byte(d::FIELD_STATE)?;
        let open = state == STATE_OPEN || state == STATE_BATTLE;
        let pending = self.byte(d::EFFECT_PENDING).is_some_and(|pending| pending & 0x80 != 0);
        let step = self.step()?;
        let cursor = usize::from(self.cursor()?);
        match self.screen()? {
            // A battle's object that goes on to the action screen, with the use's windows still up: one that works on an
            // enemy asks which first.
            SCREEN_BATTLE_EFFECT if self.in_battle() && pending && step == ITEMS_CHOICE_STEP => {
                let asks = self.byte(d::EFFECT_STEP)? <= ASKING_STEP;
                if ON_AN_ENEMY.contains(&object) {
                    Some(if asks { self.targets() } else { UsePhase::Working })
                } else {
                    Some(used())
                }
            }
            SCREEN_ITEMS if shown && state == STATE_SCENE => Some(used()),
            SCREEN_ITEMS if open => match step {
                0 => shown.then_some(UsePhase::Working),
                ITEMS_LIST_STEP => None,
                // An effect that runs on the Use or Drop window itself says so there.
                ITEMS_CHOICE_STEP if pending => Some(used()),
                ITEMS_CHOICE_STEP => Some(UsePhase::Choice { cursor }),
                ITEMS_DROP_STEP => Some(UsePhase::DropAsk { cursor }),
                REFUSED_STEP => Some(UsePhase::Message("Item is not usable!".to_owned())),
                MAXIMUM_STEP => Some(UsePhase::Message("Can't use. You are at max!".to_owned())),
                _ if label.card => Some(UsePhase::Cards { hand: self.hand(), cursor }),
                _ => Some(UsePhase::Members { cursor, asks: !pending }),
            },
            _ => None,
        }
    }

    /// The original's enemy list: the enemies that fight, in the order of their places, and the row of its cursor.
    pub(super) fn targets(&self) -> UsePhase {
        let place = self.cursor().map(usize::from);
        let (mut foes, mut cursor) = (Vec::new(), None);
        for (at, slot) in PLACES.into_iter().enumerate() {
            let record = ENEMY_RECORDS + ENEMY_SIZE * slot;
            if self.byte(record).is_none_or(|flags| flags & FIGHTS == 0) {
                continue;
            }
            if place == Some(at) {
                cursor = Some(foes.len());
            }
            let unit = usize::from(self.byte(record + ENEMY_UNIT).unwrap_or_default());
            foes.push(Foe {
                name: self.labels.units.get(unit).cloned().unwrap_or_default(),
                hp: self.word(record + ENEMY_HP).unwrap_or_default(),
                max_hp: self.word(record + ENEMY_MAX_HP).unwrap_or_default(),
            });
        }
        UsePhase::Target { foes, cursor }
    }

    /// The screen of the use: the object, the party and what the original does.
    #[must_use]
    pub fn use_view(&self) -> UseView {
        let object = self.byte(d::MENU_ITEM_ID).map(shown_as).and_then(|object| {
            let label = self.object_label(object)?;
            Some(ssd_menus::view::Selected {
                object,
                name: label.name.clone(),
                price: label.price,
                help: label.help.clone(),
                battle: label.battle,
                field: label.field,
            })
        });
        let phase = self.item_use(true).unwrap_or(UsePhase::Working);
        UseView { object, members: self.party(), phase }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu::WRAM_BASE;
    use ssd_menus::{Labels, ObjectLabel};

    fn labels() -> Labels {
        let mut objects = vec![ObjectLabel::default(); 40];
        objects[2] = ObjectLabel { name: "Bulma".into(), member: true, ..ObjectLabel::default() };
        objects[10] = ObjectLabel { name: "Yemma".into(), card: true, ..ObjectLabel::default() };
        objects[15] = ObjectLabel { name: "Porunga".into(), ..ObjectLabel::default() };
        objects[23] = ObjectLabel { name: "D.Radar".into(), ..ObjectLabel::default() };
        Labels { objects, ..Labels::default() }
    }

    fn set(ram: &mut [u8], address: u32, value: u8) {
        ram[(address - WRAM_BASE) as usize] = value;
    }

    /// The Item screen of the field, using Bulma at `step`.
    fn using(step: u8) -> Vec<u8> {
        let mut ram = vec![0_u8; 0x2_0000];
        set(&mut ram, d::FIELD_STATE, 1);
        set(&mut ram, d::MENU_SCREEN, SCREEN_ITEMS);
        set(&mut ram, d::MENU_STEP, step);
        set(&mut ram, d::MENU_ITEM_ID, 2);
        set(&mut ram, d::MAP_ENTRY_VALUE, 1);
        ram
    }

    fn phase(ram: &[u8], shown: bool) -> Option<UsePhase> {
        let labels = labels();
        MenuProbe::new(ram, &labels).item_use(shown)
    }

    #[test]
    fn the_steps_of_a_use_are_the_screens_parts() {
        let message = |text: &str| Some(UsePhase::Message(text.to_owned()));
        assert_eq!(phase(&using(1), false), None, "the list is the bag's screen");
        assert_eq!(phase(&using(2), false), Some(UsePhase::Choice { cursor: 1 }));
        for step in [3, 4, 5, 7, 9] {
            let asks = Some(UsePhase::Members { cursor: 1, asks: true });
            assert_eq!(phase(&using(step), false), asks, "{step}");
        }
        assert_eq!(phase(&using(6), false), Some(UsePhase::DropAsk { cursor: 1 }));
        assert_eq!(phase(&using(8), false), message("Item is not usable!"));
        assert_eq!(phase(&using(10), false), message("Can't use. You are at max!"));
        let mut working = using(4);
        set(&mut working, d::EFFECT_PENDING, 0x80);
        assert_eq!(phase(&working, false), Some(UsePhase::Members { cursor: 1, asks: false }));
        let mut card = using(5);
        set(&mut card, d::MENU_ITEM_ID, 10);
        assert!(matches!(phase(&card, false), Some(UsePhase::Cards { cursor: 1, .. })));
        let mut running = using(2);
        set(&mut running, d::EFFECT_PENDING, 0xC0);
        assert_eq!(phase(&running, false), message("Bulma used."));
    }

    #[test]
    fn a_menu_left_over_is_not_a_use() {
        // The screen byte stays 2 after the menu closed, and a scene of the field holds it with state 5.
        for state in [0, 5, 0x0F] {
            let mut ram = using(4);
            set(&mut ram, d::FIELD_STATE, state);
            assert_eq!(phase(&ram, false), None, "state {state}");
        }
        assert_eq!(phase(&using(0), false), None, "the screen being drawn");
        assert_eq!(phase(&using(0), true), Some(UsePhase::Working), "between two steps");
        let mut scene = using(4);
        set(&mut scene, d::FIELD_STATE, 5);
        assert_eq!(phase(&scene, true), Some(UsePhase::Message("Bulma used.".to_owned())));
    }

    #[test]
    fn the_scouters_use_says_when_it_reads() {
        for object in [16, 17] {
            let mut ram = using(2);
            set(&mut ram, d::MENU_ITEM_ID, object);
            set(&mut ram, d::EFFECT_PENDING, 0xC0);
            let mut labels = labels();
            labels.objects[usize::from(object)] =
                ObjectLabel { name: "Scouter".into(), ..ObjectLabel::default() };
            let wanted = Some(UsePhase::Message(SCOUTER_ON.to_owned()));
            assert_eq!(MenuProbe::new(&ram, &labels).item_use(false), wanted, "{object}");
        }
    }

    #[test]
    fn a_battle_object_on_an_enemy_waits_on_the_action_screen() {
        let mut ram = using(2);
        set(&mut ram, d::FIELD_STATE, 2);
        set(&mut ram, d::CONTEXT_61, 1);
        set(&mut ram, d::MENU_SCREEN, SCREEN_BATTLE_EFFECT);
        assert_eq!(phase(&ram, true), None, "the battle's own action screen");
        set(&mut ram, d::EFFECT_PENDING, 0xC0);
        assert_eq!(phase(&ram, false), Some(UsePhase::Message("Bulma used.".to_owned())));
    }

    #[test]
    fn an_object_on_an_enemy_lists_the_enemies_by_place_with_the_originals_cursor() {
        let mut ram = using(2);
        set(&mut ram, d::FIELD_STATE, 2);
        set(&mut ram, d::CONTEXT_61, 1);
        set(&mut ram, d::MENU_SCREEN, SCREEN_BATTLE_EFFECT);
        set(&mut ram, d::EFFECT_PENDING, 0xC0);
        set(&mut ram, d::EFFECT_STEP, 1);
        set(&mut ram, d::MENU_ITEM_ID, 18);
        // Slots 1 and 2 fight (places 1 and 3), slot 0 is empty; the cursor is on place 3.
        for (slot, unit, hp) in [(1, 5, 60), (2, 6, 200)] {
            let record = ENEMY_RECORDS + ENEMY_SIZE * slot;
            set(&mut ram, record, FIGHTS);
            set(&mut ram, record + ENEMY_UNIT, unit);
            set(&mut ram, record + ENEMY_HP, hp);
            set(&mut ram, record + ENEMY_MAX_HP, 200);
        }
        set(&mut ram, d::MAP_ENTRY_VALUE, 3);
        let mut labels = labels();
        labels.objects[18] = ObjectLabel { name: "Yajirob".into(), ..ObjectLabel::default() };
        labels.units = (0..7).map(|unit| format!("unit {unit}")).collect();
        let foe = |name: &str, hp| Foe { name: name.into(), hp, max_hp: 200 };
        let foes = vec![foe("unit 5", 60), foe("unit 6", 200)];
        let wanted = Some(UsePhase::Target { foes, cursor: Some(1) });
        assert_eq!(MenuProbe::new(&ram, &labels).item_use(false), wanted);
        set(&mut ram, d::EFFECT_STEP, 2);
        assert_eq!(
            MenuProbe::new(&ram, &labels).item_use(false),
            Some(UsePhase::Working),
            "chosen"
        );
    }

    #[test]
    fn a_failed_launch_stays_the_launch_card_and_says_the_originals_line() {
        let mut ram = using(2);
        set(&mut ram, d::MENU_ITEM_ID, LAUNCH_FAILED);
        set(&mut ram, d::EFFECT_PENDING, 0x80);
        let mut labels = labels();
        labels.objects[usize::from(LAUNCH)] = ObjectLabel {
            name: "Launch".into(),
            help: vec!["Her help.".into()],
            ..ObjectLabel::default()
        };
        labels.objects[usize::from(LAUNCH_FAILED)] =
            ObjectLabel { name: "broken".into(), ..ObjectLabel::default() };
        labels.launch_failed = "It failed.".into();
        let probe = MenuProbe::new(&ram, &labels);
        let wanted = Some(UsePhase::Message("It failed.".to_owned()));
        assert_eq!(probe.item_use(false), wanted);
        let shown = probe.use_view().object.expect("the card");
        assert_eq!((shown.object, shown.name.as_str()), (LAUNCH, "Launch"));
        assert_eq!(shown.help, ["Her help."]);
    }

    #[test]
    fn porunga_and_the_radar_have_their_own_screens() {
        for object in [15, 23] {
            let mut ram = using(4);
            set(&mut ram, d::MENU_ITEM_ID, object);
            assert_eq!(phase(&ram, true), None, "{object}");
        }
    }
}
