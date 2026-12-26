//! The keeper of the bag: it binds the bag to the save the game runs on, keeps the original's item
//! list in step with the bag, and writes the list the HD stages for a use. Pure: it reads work RAM
//! and the battery save it is given, and returns the host events the frame must apply.
//!
//! The original adds an entry for each unit it takes (a pickup, a purchase, a battle drop) and removes
//! one when a unit is used, dropped or sold. The keeper compares the list with the one it last wrote
//! (a difference of the two sequences, [`diff`]): an added entry is a unit for the bag, a removed one
//! is a unit gone from its stack. Then it writes the list back as the bag projects it
//! ([`Bag::project`]), so the original always sees the list the bag implies.

use super::trade::Deal;
use crate::data as d;
use crate::mods::chapter::LOAD_SLOT;
use ssd_menus::bag::{Bag, Class, LIST_FULL, Rules, Sidecar};
use ssd_menus::screens::shop::Trade;
use ssd_menus::{Labels, ObjectLabel};
use ssd_oracle::HostEvent;
use ssd_save::{CHECKSUM_OFFSET, IMAGE_LEN, PAGE_LEN, SLOT_BASES, SaveFile, SlotStatus};
use std::borrow::Cow;

/// The tag of the application event that binds the bag: its payload is the bag's bytes.
pub const BIND_TAG: u8 = 1;
/// The tag of the application event of the item spawner: its payload is the object and the count, so a replay puts
/// the same units in the bag.
pub const SPAWN_TAG: u8 = 3;
/// The bus address of the item list's state words (`item_extra`), one word an entry.
const EXTRA: u32 = d::ITEM_EXTRA;
/// Offsets of the list and the count inside a save slot: the page starts at `$00:0100`, the image at
/// `$7E:2800`, and the state words lie in the image.
const PAGE_COUNT: usize = (d::ITEM_COUNT - 0x7E_0100) as usize;
const PAGE_ZENI: usize = (d::ZENI - 0x7E_0100) as usize;
const IMAGE_EXTRA: usize = (EXTRA - 0x7E_2800) as usize;
/// The bytes of the list: 24 entries of two bytes, and the state words of the same entries.
const LIST_BYTES: usize = 2 * LIST_FULL;
/// Objects of the game (ids 0 to 39).
const OBJECTS: usize = 40;
/// `game_mode` of the Game Over screen (`$24`, main loop mode `$0D`; bit 7 is the mode's init flag).
const GAME_OVER_MODE: u8 = 0x0D;
/// The scene of Gohan's practice fight with Piccolo in the cave (`scene_id`). Losing that fight is no Game Over: the init
/// of mode `$0D` (`00:9535`) first asks `00:9569`, which is true with a scene under way (bit 7 of `state_1648`) and this
/// scene, and then goes back to the main loop (`00:8B7A`) instead of the screen; the story goes on (Piccolo sends Gohan
/// to the spring) while the mode stays `$0D` until the next battle.
const PRACTICE_SCENE: u8 = 0x04;
/// Bit 7 of `state_1648`: a scene is under way.
const SCENE_UNDER_WAY: u8 = 0x80;
/// The word after the page in work RAM: the slot loader (`03:E5FC`) copies the page of a slot with the word that follows
/// it, the slot's checksum, and nothing else of the game writes it.
const LOADED_CHECKSUM: u32 = 0x7E_01FE;
/// The number of members of the party, 0 until a game starts.
const PARTY_COUNT: u32 = 0x7E_01BB;
/// `game_mode` of the title, as the boot sets it: with no party in work RAM no game has started.
const TITLE_MODE: u8 = 0x87;
/// `game_mode` of Continue's "Which slot?" list, which loads each of the three slots in turn to draw it, and of its "Load
/// game?" question, a map mode while [`CONTINUE_STEP`] is not 0.
const CONTINUE_MODE: u8 = 0x0E;
const QUESTION_MODE: u8 = 0x03;
/// The step of Continue (`$0D8D`): 0 on the list and in the game, 1 and 2 on the question. Only Continue writes it.
const CONTINUE_STEP: u32 = 0x7E_0D8D;

/// One entry of the list as the keeper last wrote it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Shown {
    id: u32,
    object: u8,
    extra: u16,
}

/// The save the bag belongs to: its slot and the checksum word the bag was last saved with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Save {
    slot: u8,
    checksum: u16,
}

/// What the slot loader (`03:E5FC`) left in work RAM of the save it copied: the slot it was asked for ([`LOAD_SLOT`]) and
/// the slot's checksum word ([`LOADED_CHECKSUM`]). The boot clears both and only the loader sets them again, so they name
/// the save a run started from for as long as it lasts, whatever its list and its money are by then; a new game has 0 in
/// both. The save's list and money do not name it: two slots can hold the same, and a run passes through the list of
/// another slot, or through its own saved list again, by using and finding objects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Loaded {
    slot: u8,
    checksum: u16,
}

impl Loaded {
    fn of(wram: &[u8]) -> Self {
        let read = |address: u32| wram.get(address as usize - 0x7E_0000).copied().unwrap_or(0);
        Self {
            slot: read(LOAD_SLOT),
            checksum: u16::from_le_bytes([read(LOADED_CHECKSUM), read(LOADED_CHECKSUM + 1)]),
        }
    }

    /// The slot of `sram` that is still the save that was loaded.
    fn save(self, sram: &[u8]) -> Option<Save> {
        let Self { slot, checksum } = self;
        (usize::from(slot) < ssd_save::SLOT_COUNT && good_checksum(sram, slot) == Some(checksum))
            .then_some(Save { slot, checksum })
    }
}

/// Whether the game is between two runs: on the title, or in Continue before the Yes of "Load game?". Work RAM holds no
/// run then, though Continue leaves in it the save of each slot it draws.
pub(super) fn between_runs(wram: &[u8]) -> bool {
    let read = |address: u32| wram.get(address as usize - 0x7E_0000).copied().unwrap_or(0);
    let mode = read(d::GAME_MODE);
    let no_party = || read(d::PARTY_RECORDS) == 0 && read(PARTY_COUNT) == 0;
    (mode == TITLE_MODE && no_party())
        || mode & 0x7F == CONTINUE_MODE
        || (mode & 0x7F == QUESTION_MODE && read(CONTINUE_STEP) != 0)
}

/// The bag of a run and the list the original sees of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Keeper {
    rules: Rules,
    bag: Option<Bag>,
    save: Option<Save>,
    /// The save the run was loaded from when the bag was bound ([`Loaded`]): another one is another run.
    loaded: Loaded,
    /// The bag is a replay's ([`Keeper::bind_recorded`]): the replay binds it again itself at each load.
    recorded: bool,
    shown: Vec<Shown>,
    /// The stack a use staged at the top of the list, kept there until the use is over ([`Keeper::release`]): the
    /// original's effect finds its entry by its row, so the list does not move under it (a wish of Porunga changes the
    /// entry's state word, and the list written back in the bag's order would put another object on that row).
    front: Option<u32>,
    /// A sale of the shop was under way at the last frame ([`Keeper::sync_shop`]).
    sale: bool,
    /// The Game Over screen was up at the last frame: the run is over, and the frame after it is the boot.
    over: bool,
    /// The mode `$0D` of the last frame is a lost practice fight ([`PRACTICE_SCENE`]), not the Game Over screen.
    practice: bool,
}

impl Keeper {
    /// A keeper with no bag yet: it binds when the game has a save or a list to keep.
    #[must_use]
    pub fn new(rules: Rules) -> Self {
        Self {
            rules,
            bag: None,
            save: None,
            loaded: Loaded { slot: 0, checksum: 0 },
            recorded: false,
            shown: Vec::new(),
            front: None,
            sale: false,
            over: false,
            practice: false,
        }
    }

    /// Whether the bag is bound.
    #[must_use]
    pub fn bound(&self) -> bool {
        self.bag.is_some()
    }

    /// The save slot and its checksum word the bag is bound to; `None` for a bag of a new game (or none).
    #[must_use]
    pub fn bound_save(&self) -> Option<(u8, u16)> {
        self.save.map(|save| (save.slot, save.checksum))
    }

    /// The bag, once bound.
    #[must_use]
    pub fn bag(&self) -> Option<&Bag> {
        self.bag.as_ref()
    }

    /// Lets the bag go when the run it was bound in is over: the game is on the title or in Continue ([`between_runs`]),
    /// or it has loaded a save since. The next [`Keeper::bind`] starts from what the game holds then. A replay's bag
    /// stays: the replay has the binds of its loads.
    pub fn follow_run(&mut self, wram: &[u8]) {
        if self.bag.is_some()
            && !self.recorded
            && (between_runs(wram) || self.loaded != Loaded::of(wram))
        {
            *self = Self::new(self.rules);
        }
    }

    /// Binds the bag to the save the game runs on, when it is not bound yet. That save is the one the game loaded
    /// ([`Loaded`]), while the slot still holds it and work RAM has its list and its money. Then the slot's sidecar bag
    /// is taken if the sidecar has one for the slot's checksum; for a save changed by another way the bag is made again
    /// from the list. Without such a slot, a `fresh` bind (a new game in the field) makes the bag
    /// from the list too. Returns the bind event and the list's writes, or nothing when there is nothing to bind yet.
    pub fn bind(
        &mut self,
        wram: &[u8],
        labels: &Labels,
        sram: Option<&[u8]>,
        sidecar: &Sidecar,
        fresh: bool,
    ) -> Vec<HostEvent> {
        if self.bag.is_some() || between_runs(wram) {
            return Vec::new();
        }
        let listed = read_list(wram);
        let loaded = Loaded::of(wram);
        let save = sram
            .and_then(|sram| loaded.save(sram).filter(|save| slot_matches(sram, save.slot, wram)));
        let bag = match save {
            Some(Save { slot, checksum }) => {
                self.save = save;
                sidecar
                    .bag_for(slot, checksum)
                    .cloned()
                    .map(|mut bag| {
                        // The options of this run apply to the bag it saved.
                        bag.set_rules(self.rules);
                        // A bag saved under older rules is brought up to today's (state objects stack).
                        bag.coalesce();
                        bag
                    })
                    .unwrap_or_else(|| self.rebuild(&listed, labels))
            }
            None if fresh && list_is_sane(wram, labels) => {
                if loaded.checksum != 0 {
                    log::warn!(
                        "the game runs on a save that slot {} does not hold any more: its bag is made again from the game's own list, one card for each of its rows",
                        u32::from(loaded.slot) + 1
                    );
                }
                self.rebuild(&listed, labels)
            }
            None => return Vec::new(),
        };
        let payload = bag.to_bytes();
        self.bag = Some(bag);
        self.loaded = loaded;
        let mut events = vec![HostEvent::App { tag: BIND_TAG, payload }];
        events.extend(self.project(wram, labels, None));
        events
    }

    /// Binds to a bag the replay recorded (its bind event's payload), instead of the save and the
    /// sidecar. Returns the list's writes.
    ///
    /// # Errors
    ///
    /// The payload is not a bag.
    pub fn bind_recorded(
        &mut self,
        payload: &[u8],
        wram: &[u8],
        labels: &Labels,
    ) -> Result<Vec<HostEvent>, String> {
        self.bag = Some(Bag::from_bytes(payload)?);
        self.loaded = Loaded::of(wram);
        self.recorded = true;
        Ok(self.project(wram, labels, None))
    }

    /// A bag kept beside a save state of the window ([`super::driver::Driver::session_bytes`]), bound again after the
    /// state is loaded, with the save it belonged to: the list is written as the bag projects it.
    pub fn restore(
        &mut self,
        mut bag: Bag,
        save: Option<(u8, u16)>,
        wram: &[u8],
        labels: &Labels,
    ) -> Vec<HostEvent> {
        bag.set_rules(self.rules);
        bag.coalesce();
        let payload = bag.to_bytes();
        self.bag = Some(bag);
        self.save = save.map(|(slot, checksum)| Save { slot, checksum });
        self.loaded = Loaded::of(wram);
        self.front = None;
        self.over = false;
        let mut events = vec![HostEvent::App { tag: BIND_TAG, payload }];
        events.extend(self.project(wram, labels, None));
        events
    }

    /// The Game Over screen ends the run. While it is up the keeper leaves the list alone, and on the first frame after
    /// it, the boot (which clears the list and shows the title), the bag is let go: the next Continue binds the bag of
    /// the save it loads, and a New Game one of its own list, as at the first bind. Without this, the list the boot
    /// empties would read as every card used, and a Continue of the save the run was bound to would write the reduced
    /// bag over the list the game has just read from it. Returns whether the frame is part of that end.
    ///
    /// A lost practice fight sets the same mode with no screen, as the original tells (see [`PRACTICE_SCENE`]): the
    /// keeper asks what the original asks when the mode becomes `$0D`, and keeps the run going until the mode leaves it.
    fn run_over(&mut self, wram: &[u8]) -> bool {
        let read = |address: u32| wram.get(address as usize - 0x7E_0000).copied().unwrap_or(0);
        if read(d::GAME_MODE) & 0x7F == GAME_OVER_MODE {
            if !self.over
                && (self.practice
                    || (read(d::STATE_1648) & SCENE_UNDER_WAY != 0
                        && read(d::SCENE_ID) == PRACTICE_SCENE))
            {
                self.practice = true;
                return false;
            }
            self.over = true;
            return true;
        }
        self.practice = false;
        if !self.over {
            return false;
        }
        *self = Self::new(self.rules);
        true
    }

    /// The bag as the list's entries of the original: each stack as the list shows it.
    /// The list is compared with the one the keeper last wrote; what the original added or took
    /// is the bag's, and the list is written back as the bag projects it. The writes are the host's.
    pub fn sync(&mut self, wram: &[u8], labels: &Labels) -> Vec<HostEvent> {
        if self.bag.is_none() || self.run_over(wram) {
            return Vec::new();
        }
        // The game clears or loads the list in steps (a save being loaded, for one, passes through
        // a list of 255s): an insane list is not a change of the bag, so the bag waits for it.
        if !list_is_sane(wram, labels) {
            return Vec::new();
        }
        let listed = read_list(wram);
        let same = listed.len() == self.shown.len()
            && listed
                .iter()
                .zip(&self.shown)
                .all(|(&(object, extra), shown)| shown.object == object && shown.extra == extra);
        if same {
            return Vec::new();
        }
        // A load under a replay's bag (any other bag has been let go, [`Keeper::follow_run`]): the list is the save's,
        // not a change of the bag, and the replay binds the bag of that load.
        let loaded = Loaded::of(wram);
        if self.loaded != loaded {
            self.loaded = loaded;
            return self.project(wram, labels, None);
        }
        let Some(bag) = self.bag.as_mut() else { return Vec::new() };
        let (removed, added) = diff(&self.shown, &listed);
        // The row of the staged stack: a unit the original changes there (a new state word) stays the front.
        let front_row = self.shown.iter().position(|shown| Some(shown.id) == self.front);
        for index in removed {
            bag.take(self.shown[index].id, 1);
        }
        for index in added {
            let (object, extra) = listed[index];
            let class = class_of(labels, object);
            // A unit the bag cannot take is not kept: the list is written back without it below.
            let id = bag.add(object, extra, class);
            if let (Ok(id), true) = (id, front_row == Some(index)) {
                self.front = Some(id);
            }
        }
        let front = self.front;
        self.project(wram, labels, front)
    }

    /// [`Keeper::sync`] for a frame of the game in which the shop may be selling. The shop's sale takes an entry off the
    /// count and marks it at the A, and takes it out of the list about a hundred frames later, when its message has run:
    /// between the two the list is in transit (`pending`), so the bag does not follow it. The frame after the entry is
    /// out, the bag takes the unit off its stack and the list is written back as the bag projects it (the stack stays,
    /// with one unit less, or the row is gone with the last unit). The shop has made its own copy of the list for its
    /// Sell screen ([`d::SHOP_STOCK`]) by then, one entry short, and redraws the screen from it: the copy is written
    /// as the list too, so the screen keeps the rows of the stacks that still have units.
    pub fn sync_shop(&mut self, wram: &[u8], labels: &Labels, pending: bool) -> Vec<HostEvent> {
        if pending {
            self.sale = true;
            return Vec::new();
        }
        let mut events = self.sync(wram, labels);
        if std::mem::take(&mut self.sale) {
            events.extend(self.stock_writes(wram, labels));
        }
        events
    }

    /// The writes that make the shop's copy of the list ([`d::SHOP_STOCK`]) the list the keeper last wrote.
    fn stock_writes(&self, wram: &[u8], labels: &Labels) -> Vec<HostEvent> {
        vec![
            HostEvent::Wram {
                address: d::SHOP_STOCK,
                bytes: entry_bytes(&self.shown, labels, group_of(wram)),
            },
            HostEvent::Wram { address: d::SHOP_STOCK_COUNT, bytes: vec![self.shown.len() as u8] },
        ]
    }

    /// The item spawner: `count` units of `object` go into the bag (as many as it has room for), and the list is
    /// written back as the bag projects it. Returns the units added and the writes.
    pub fn spawn(
        &mut self,
        wram: &[u8],
        labels: &Labels,
        object: u8,
        count: u8,
    ) -> (u8, Vec<HostEvent>) {
        let Some(bag) = self.bag.as_mut() else { return (0, Vec::new()) };
        let class = class_of(labels, object);
        let mut added = 0;
        while added < count && bag.add(object, 0, class).is_ok() {
            added += 1;
        }
        (added, self.project(wram, labels, None))
    }

    /// How many units of `object` a shop can sell to the player one after the other: until the original refuses one, its
    /// list being full, or the bag has no room (at most a stack's units at a time).
    pub(super) fn room_for(&self, labels: &Labels, object: u8) -> u16 {
        let Some(mut bag) = self.bag.clone() else { return 0 };
        let class = class_of(labels, object);
        let mut units = 0;
        while units < bag.rules().stack
            && bag.project(self.front).len() < LIST_FULL
            && bag.add(object, 0, class).is_ok()
        {
            units += 1;
        }
        units
    }

    /// The other units of a trade the original has made one of (`super::trade`): they leave the stack of the row sold, whose
    /// last unit is the original's to take out, or join the bag as the unit it added. Returns the list's writes.
    pub(super) fn trade_more(
        &mut self,
        wram: &[u8],
        labels: &Labels,
        deal: Deal,
    ) -> Vec<HostEvent> {
        let Some(bag) = self.bag.as_mut() else { return Vec::new() };
        match deal.trade {
            Trade::Sell => {
                if let Some(shown) = self.shown.get(usize::from(deal.row))
                    && shown.object == deal.object
                    && let Some(stack) = bag.stack(shown.id)
                {
                    let units = deal.more.min(stack.count - 1);
                    bag.take(shown.id, units);
                }
                // The original's list is in transit until its message has run: nothing is written into it.
                Vec::new()
            }
            Trade::Buy => {
                let class = class_of(labels, deal.object);
                for _ in 0..deal.more {
                    if bag.add(deal.object, 0, class).is_err() {
                        break;
                    }
                }
                let front = self.front;
                self.project(wram, labels, front);
                // Written even when the entries are the same: the attribute of the unit the original added is still 0, and
                // the purchase after it would have filled it
                list_writes(&self.shown, labels, group_of(wram))
            }
        }
    }

    /// Whether the item spawner warns before `object`: a key item of the bag (the story bit, or a Dragon Ball), or one
    /// the story hands out itself (`ssd_menus::bag::story_object`).
    #[must_use]
    pub fn story(labels: &Labels, object: u8) -> bool {
        ssd_menus::bag::story_object(
            labels.objects.get(usize::from(object)).is_some_and(|label| label.story),
            object,
        )
    }

    /// The list writes that show `front` first, as the HD stages a use: the stack goes to the first
    /// row, where the original's own use takes it.
    pub fn stage(&mut self, wram: &[u8], labels: &Labels, front: u32) -> Vec<HostEvent> {
        self.front = Some(front);
        self.project(wram, labels, Some(front))
    }

    /// The units of the stack the original's list shows at `row`, for a screen of the original that lists the bag's
    /// objects without their counts (the shop's Sell list). `None` when the row is not a row of the list as the keeper
    /// last wrote it (the list changed under the screen), so a count is never drawn beside another object.
    #[must_use]
    pub fn count_at(&self, wram: &[u8], row: usize) -> Option<u16> {
        let shown = self.shown.get(row)?;
        let (object, extra) = *read_list(wram).get(row)?;
        if object != shown.object || extra != shown.extra {
            return None;
        }
        self.bag.as_ref()?.stack(shown.id).map(|stack| stack.count)
    }

    /// The units of the stack at `row` of the shop's Sell list: [`Keeper::count_at`], and while a sale runs, with the list
    /// in transit, those of the row as it was, without the one the original is taking out of the row under the cursor.
    #[must_use]
    pub(super) fn stock_at(&self, wram: &[u8], row: usize) -> Option<u16> {
        if !self.sale {
            return self.count_at(wram, row);
        }
        let stack = self.bag.as_ref()?.stack(self.shown.get(row)?.id)?;
        let cursor = wram.get(d::MENU_ROW as usize - 0x7E_0000).copied().unwrap_or(0);
        Some(stack.count - u16::from(row == usize::from(cursor)))
    }

    /// Whether a sale runs: the original has not taken the unit off its list yet, nor the keeper out of the bag.
    pub(super) fn selling(&self) -> bool {
        self.sale
    }

    /// Whether a use's stack is held at the top of the list.
    #[must_use]
    pub fn staged(&self) -> bool {
        self.front.is_some()
    }

    /// The use is over: the list follows the bag's order again from its next change.
    pub fn release(&mut self) {
        self.front = None;
    }

    /// The bag to keep for a save the game wrote: the slot, its checksum word and the bag. That is the slot of the Save
    /// that has just completed (`completed`, its slot and checksum word), also when it is not the run's own; without
    /// one, the run's own slot when its checksum word changed. A run with no save of its own (a new game) belongs to
    /// the slot of its first Save, and to none before, however much a slot looks like it.
    pub fn saved(
        &mut self,
        sram: Option<&[u8]>,
        completed: Option<(u8, u16)>,
    ) -> Option<(u8, u16, Bag)> {
        let bag = self.bag.as_ref()?;
        let own = self.save;
        let (slot, checksum) = completed.or_else(|| {
            let own = own?;
            let checksum = good_checksum(sram?, own.slot)?;
            (checksum != own.checksum).then_some((own.slot, checksum))
        })?;
        if own.is_none_or(|own| own.slot == slot) {
            self.save = Some(Save { slot, checksum });
        }
        Some((slot, checksum, bag.clone()))
    }

    /// A bag of the list's entries, as a new game's bag: each entry is a unit, and the entries the
    /// bag cannot take are left out.
    fn rebuild(&self, listed: &[(u8, u16)], labels: &Labels) -> Bag {
        let mut bag = Bag::new(self.rules);
        for &(object, extra) in listed {
            let _ = bag.add(object, extra, class_of(labels, object));
        }
        bag
    }

    /// Projects the bag (with `front` first) and writes the list when it is not the projection.
    fn project(&mut self, wram: &[u8], labels: &Labels, front: Option<u32>) -> Vec<HostEvent> {
        let Some(bag) = self.bag.as_ref() else { return Vec::new() };
        let shown: Vec<Shown> = bag
            .project(front)
            .into_iter()
            .filter_map(|id| bag.stack(id))
            .map(|stack| Shown { id: stack.id, object: stack.object, extra: stack.extra })
            .collect();
        let listed = read_list(wram);
        let same = listed.len() == shown.len()
            && listed
                .iter()
                .zip(&shown)
                .all(|(&(object, extra), shown)| shown.object == object && shown.extra == extra);
        let writes = if same { Vec::new() } else { list_writes(&shown, labels, group_of(wram)) };
        self.shown = shown;
        writes
    }
}

/// The class of an object of the list: its story bit comes from the labels.
fn class_of(labels: &Labels, object: u8) -> Class {
    let story = labels.objects.get(usize::from(object)).is_some_and(|label| label.story);
    Class::of(object, story)
}

/// The story's Gohan: `01:C535` compares each entry of the list with `$1A`.
const GOHAN: u8 = 0x1A;
/// `encounter_group_index` of the first Raditz battle, where Gohan can be called.
const RADITZ_GROUP: u8 = 5;
/// Gohan's attribute in that battle: INT (bit 7) and cannot be dropped (bit 2), without the story bit.
const GOHAN_CALLED: u8 = 0x84;

/// The attribute the original's list gives `object` now, from `attribute`, its attribute in the table
/// (`item_attributes`), and `group`, the encounter group of the battle (`encounter_group_index`). `01:C535` writes each
/// entry's attribute from the table, except Gohan's when the group is the first Raditz battle's: there it is "INT,
/// cannot be dropped", so that he can be called, the one way to hurt Raditz (`docs/re/data/menus.md`). Every other
/// object, and Gohan in any other group, keeps its table attribute.
pub(crate) fn attribute_now(object: u8, attribute: u8, group: u8) -> u8 {
    if object == GOHAN && group == RADITZ_GROUP { GOHAN_CALLED } else { attribute }
}

/// The label of `object` with its attribute as it is now ([`attribute_now`]): the catalogue's label, or, when the
/// attribute now is another one, a copy whose attribute and flags are those of the attribute now.
pub(crate) fn label_now(labels: &Labels, object: u8, group: u8) -> Option<Cow<'_, ObjectLabel>> {
    let label = labels.objects.get(usize::from(object))?;
    let attribute = attribute_now(object, label.attribute, group);
    if attribute == label.attribute {
        return Some(Cow::Borrowed(label));
    }
    Some(Cow::Owned(ObjectLabel {
        attribute,
        battle: attribute & 0x80 != 0,
        field: attribute & 0x40 != 0,
        story: attribute & 0x20 != 0,
        fixed: attribute & 0x04 != 0,
        member: attribute & 0x08 != 0,
        card: attribute & 0x10 != 0,
        ..label.clone()
    }))
}

/// The encounter group of the battle in work RAM (`encounter_group_index`); 0 when the snapshot does not hold it.
fn group_of(wram: &[u8]) -> u8 {
    wram.get(d::ENCOUNTER_GROUP_INDEX as usize - 0x7E_0000).copied().unwrap_or(0)
}

/// Whether work RAM holds a list the game could have made: a count of at most 24 entries, each of
/// a known object: one of the game's, or a new object of the run's data packs (its label has a name). Work RAM is random until the game loads something, so a fresh bind waits for this.
fn list_is_sane(wram: &[u8], labels: &Labels) -> bool {
    let count = usize::from(wram.get(d::ITEM_COUNT as usize - 0x7E_0000).copied().unwrap_or(0));
    let known = |object: u8| {
        let object = usize::from(object);
        object < OBJECTS || labels.objects.get(object).is_some_and(|label| !label.name.is_empty())
    };
    count <= LIST_FULL && read_list(wram).iter().all(|&(object, _)| known(object))
}

/// The list's entries in work RAM: the count (at most 24) and each entry's object and state word.
fn read_list(wram: &[u8]) -> Vec<(u8, u16)> {
    let count = usize::from(wram.get(d::ITEM_COUNT as usize - 0x7E_0000).copied().unwrap_or(0));
    (0..count.min(LIST_FULL))
        .map(|index| {
            let object =
                wram.get(d::ITEM_LIST as usize - 0x7E_0000 + 2 * index).copied().unwrap_or(0);
            let at = EXTRA as usize - 0x7E_0000 + 2 * index;
            let extra = u16::from_le_bytes([
                wram.get(at).copied().unwrap_or(0),
                wram.get(at + 1).copied().unwrap_or(0),
            ]);
            (object, extra)
        })
        .collect()
}

/// The writes of the list `shown` in work RAM: the entries and their state words, and the count. Each entry's
/// attribute is the one the original's list has now ([`attribute_now`], with the encounter group `group`).
fn list_writes(shown: &[Shown], labels: &Labels, group: u8) -> Vec<HostEvent> {
    let mut extras = vec![0_u8; LIST_BYTES];
    for (index, entry) in shown.iter().enumerate() {
        extras[2 * index..2 * index + 2].copy_from_slice(&entry.extra.to_le_bytes());
    }
    vec![
        HostEvent::Wram { address: d::ITEM_LIST, bytes: entry_bytes(shown, labels, group) },
        HostEvent::Wram { address: EXTRA, bytes: extras },
        HostEvent::Wram { address: d::ITEM_COUNT, bytes: vec![shown.len() as u8] },
    ]
}

/// The entries of the list `shown` as the original keeps them: 24 of two bytes, the object and its attribute.
fn entry_bytes(shown: &[Shown], labels: &Labels, group: u8) -> Vec<u8> {
    let mut entries = vec![0_u8; LIST_BYTES];
    for (index, entry) in shown.iter().enumerate() {
        let attribute = label_now(labels, entry.object, group).map_or(0, |label| label.attribute);
        entries[2 * index] = entry.object;
        entries[2 * index + 1] = attribute & !0x01;
    }
    entries
}

/// Pairs the entries of `shown` and `listed` that are the same in order (their longest common
/// subsequence): the indices of the shown entries that are gone, and of the listed ones that are new.
fn diff(shown: &[Shown], listed: &[(u8, u16)]) -> (Vec<usize>, Vec<usize>) {
    let (n, m) = (shown.len(), listed.len());
    let same = |i: usize, j: usize| shown[i].object == listed[j].0 && shown[i].extra == listed[j].1;
    // lengths[i][j]: the common subsequence of shown[i..] and listed[j..].
    let mut lengths = vec![vec![0_usize; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            lengths[i][j] = if same(i, j) {
                lengths[i + 1][j + 1] + 1
            } else {
                lengths[i + 1][j].max(lengths[i][j + 1])
            };
        }
    }
    let (mut removed, mut added) = (Vec::new(), Vec::new());
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if same(i, j) {
            i += 1;
            j += 1;
        } else if lengths[i + 1][j] >= lengths[i][j + 1] {
            removed.push(i);
            i += 1;
        } else {
            added.push(j);
            j += 1;
        }
    }
    removed.extend(i..n);
    added.extend(j..m);
    (removed, added)
}

/// The checksum word of save slot `slot` of the battery save, when the slot is a good save.
#[must_use]
pub fn good_checksum(sram: &[u8], slot: u8) -> Option<u16> {
    good(sram, slot).then(|| checksum_of(sram, slot))
}

/// Whether the save slot `slot` is a good save (its mark and its checksum).
fn good(sram: &[u8], slot: u8) -> bool {
    SaveFile::from_bytes(sram)
        .ok()
        .and_then(|file| file.status(usize::from(slot)).ok())
        .is_some_and(|status| status == SlotStatus::Good)
}

/// The checksum word of a slot of the battery save.
fn checksum_of(sram: &[u8], slot: u8) -> u16 {
    let at = SLOT_BASES[usize::from(slot)] + CHECKSUM_OFFSET;
    u16::from_le_bytes([sram[at], sram[at + 1]])
}

/// Whether the save slot holds the game's list and money: the count, the entries and their state
/// words, and the money, as work RAM has them when the game runs on the save.
fn slot_matches(sram: &[u8], slot: u8, wram: &[u8]) -> bool {
    let base = SLOT_BASES[usize::from(slot)];
    let page = base + IMAGE_LEN;
    let image = base;
    let count = sram[page + PAGE_COUNT];
    let wram_count = wram.get(d::ITEM_COUNT as usize - 0x7E_0000).copied().unwrap_or(0);
    if count != wram_count || count as usize > LIST_FULL {
        return false;
    }
    let listed = read_list(wram);
    let entries_match = listed.iter().enumerate().all(|(index, &(object, extra))| {
        sram[page + 2 * index] == object
            && u16::from_le_bytes([
                sram[image + IMAGE_EXTRA + 2 * index],
                sram[image + IMAGE_EXTRA + 2 * index + 1],
            ]) == extra
    });
    let zeni = u16::from_le_bytes([sram[page + PAGE_ZENI], sram[page + PAGE_ZENI + 1]]);
    let wram_zeni = u16::from_le_bytes([
        wram.get(d::ZENI as usize - 0x7E_0000).copied().unwrap_or(0),
        wram.get(d::ZENI as usize - 0x7E_0000 + 1).copied().unwrap_or(0),
    ]);
    entries_match && zeni == wram_zeni && PAGE_LEN > PAGE_COUNT
}

#[cfg(test)]
mod tests {
    use super::*;
    use ssd_menus::bag::Rules;

    fn shown(objects: &[u8]) -> Vec<Shown> {
        objects
            .iter()
            .enumerate()
            .map(|(i, &object)| Shown { id: i as u32 + 1, object, extra: 0 })
            .collect()
    }

    fn listed(objects: &[u8]) -> Vec<(u8, u16)> {
        objects.iter().map(|&object| (object, 0)).collect()
    }

    #[test]
    fn a_new_entry_at_the_end_is_the_only_added_one() {
        let (removed, added) = diff(&shown(&[2, 3, 4]), &listed(&[2, 3, 4, 9]));
        assert_eq!(removed.len(), 0);
        assert_eq!(added, [3]);
    }

    #[test]
    fn a_compacted_entry_is_the_removed_one() {
        let (removed, added) = diff(&shown(&[2, 3, 4]), &listed(&[2, 4]));
        assert_eq!(removed, [1]);
        assert_eq!(added.len(), 0);
    }

    #[test]
    fn a_removal_and_an_addition_in_one_frame_are_both_found() {
        let (removed, added) = diff(&shown(&[2, 3, 4]), &listed(&[4, 7]));
        assert_eq!(removed, [0, 1]);
        assert_eq!(added, [1]);
    }

    #[test]
    fn the_same_list_has_no_difference() {
        assert_eq!(diff(&shown(&[1, 2]), &listed(&[1, 2])), (Vec::new(), Vec::new()));
    }

    /// Work RAM with the list of `objects` (state words zero), the count and the money.
    fn wram_with(objects: &[u8], zeni: u16) -> Vec<u8> {
        let mut ram = vec![0_u8; 0x2_0000];
        ram[d::ITEM_COUNT as usize - 0x7E_0000] = objects.len() as u8;
        for (i, &object) in objects.iter().enumerate() {
            ram[d::ITEM_LIST as usize - 0x7E_0000 + 2 * i] = object;
        }
        let at = d::ZENI as usize - 0x7E_0000;
        ram[at..at + 2].copy_from_slice(&zeni.to_le_bytes());
        ram
    }

    fn apply(ram: &mut [u8], events: &[HostEvent]) {
        for event in events {
            if let HostEvent::Wram { address, bytes } = event {
                let at = *address as usize - 0x7E_0000;
                ram[at..at + bytes.len()].copy_from_slice(bytes);
            }
        }
    }

    /// Labels with the story's Gohan (26) as the catalogue has him (`$25`: a story object, cannot be dropped) and
    /// Bulma (2, INT and EXT).
    fn gohan_labels() -> Labels {
        let mut objects = vec![ObjectLabel::default(); OBJECTS];
        objects[2] =
            ObjectLabel { attribute: 0xC0, battle: true, field: true, ..ObjectLabel::default() };
        objects[26] =
            ObjectLabel { attribute: 0x25, story: true, fixed: true, ..ObjectLabel::default() };
        Labels { objects, ..Labels::default() }
    }

    #[test]
    fn the_bag_keeps_a_pack_object_and_only_one_the_set_has() {
        // The set gives object 41 alone: 40 is a gap with no label of its own.
        let mut labels = Labels { objects: vec![ObjectLabel::default(); 42], ..Labels::default() };
        labels.objects[41] = ObjectLabel { name: "Senzu".into(), ..ObjectLabel::default() };
        assert!(list_is_sane(&wram_with(&[2, 41], 0), &labels));
        assert!(!list_is_sane(&wram_with(&[40], 0), &labels), "a gap is no object");
        assert!(!list_is_sane(&wram_with(&[42], 0), &labels), "past the set");
        let plain = Labels { objects: vec![ObjectLabel::default(); OBJECTS], ..Labels::default() };
        assert!(!list_is_sane(&wram_with(&[41], 0), &plain), "without the pack");
    }

    /// The attribute byte the keeper writes for each object of a fresh bind of the list `objects`, with the
    /// encounter group `group` in work RAM.
    fn written_attributes(objects: &[u8], group: u8) -> Vec<(u8, u8)> {
        let labels = gohan_labels();
        let mut ram = wram_with(objects, 0);
        ram[d::ENCOUNTER_GROUP_INDEX as usize - 0x7E_0000] = group;
        let mut keeper = Keeper::new(Rules::default());
        let events = keeper.bind(&ram, &labels, None, &Sidecar::empty(), true);
        apply(&mut ram, &events);
        let list = d::ITEM_LIST as usize - 0x7E_0000;
        (0..read_list(&ram).len()).map(|i| (ram[list + 2 * i], ram[list + 2 * i + 1])).collect()
    }

    #[test]
    fn the_list_of_the_first_raditz_battle_is_written_with_gohan_as_int_and_not_droppable() {
        // Two Bulmas are one stack, so the list is written back.
        let written = written_attributes(&[26, 2, 2], 5);
        assert!(written.contains(&(26, 0x84)), "Gohan as 01:C535 has him there: {written:?}");
        assert!(
            written.contains(&(2, 0xC0)),
            "the other objects keep their attribute: {written:?}"
        );
    }

    #[test]
    fn the_list_of_another_battle_is_written_with_gohans_own_attribute() {
        for group in [0, 4, 6] {
            let written = written_attributes(&[26, 2, 2], group);
            assert!(
                written.contains(&(26, 0x24)),
                "group {group}: the table's, bit 0 clear: {written:?}"
            );
        }
    }

    #[test]
    fn only_gohan_in_the_first_raditz_battle_has_another_attribute_now() {
        assert_eq!(attribute_now(0x1A, 0x25, 5), 0x84);
        assert_eq!(attribute_now(0x1A, 0x25, 4), 0x25);
        assert_eq!(attribute_now(0x1B, 0x25, 5), 0x25, "another story object keeps its own");
        let labels = gohan_labels();
        let now = label_now(&labels, 26, 5).unwrap();
        assert_eq!(
            (now.attribute, now.battle, now.field, now.story, now.fixed),
            (0x84, true, false, false, true),
            "the flags are the bits of the attribute now"
        );
        assert!(matches!(label_now(&labels, 26, 4), Some(Cow::Borrowed(_))));
    }

    #[test]
    fn a_fresh_bind_takes_the_list_and_the_list_is_written_back_as_the_bag_projects_it() {
        let labels = Labels::default();
        let mut ram = wram_with(&[2, 2, 16], 40);
        let mut keeper = Keeper::new(Rules::default());
        let events = keeper.bind(&ram, &labels, None, &Sidecar::empty(), true);
        assert!(matches!(events[0], HostEvent::App { tag: BIND_TAG, .. }));
        apply(&mut ram, &events);
        let bag = keeper.bag().unwrap();
        assert_eq!(bag.stacks().len(), 2, "two Bulmas are one stack");
        assert_eq!(bag.units_of(2), 2);
        assert_eq!(read_list(&ram), [(2, 0), (16, 0)], "the list shows the stacks");
        assert!(keeper.sync(&ram, &labels).is_empty(), "nothing changed since");
    }

    #[test]
    fn the_sell_list_counts_the_stack_of_its_row_and_follows_a_sale() {
        let labels = Labels::default();
        let sidecar = Sidecar::empty();
        let mut ram = wram_with(&[2, 2, 2, 16], 0);
        let mut keeper = Keeper::new(Rules::default());
        let events = keeper.bind(&ram, &labels, None, &sidecar, true);
        apply(&mut ram, &events);
        assert_eq!(read_list(&ram), [(2, 0), (16, 0)], "three Bulmas are one row");
        assert_eq!(keeper.count_at(&ram, 0), Some(3), "the stack of three");
        assert_eq!(keeper.count_at(&ram, 1), Some(1), "a single unit");
        assert_eq!(keeper.count_at(&ram, 2), None, "no third row");
        // The original sells the row 0: it compacts the list, the stack keeps two units and the row stays.
        ram[d::ITEM_LIST as usize - 0x7E_0000..][..2].copy_from_slice(&[16, 0]);
        ram[d::ITEM_COUNT as usize - 0x7E_0000] = 1;
        let events = keeper.sync(&ram, &labels);
        apply(&mut ram, &events);
        assert_eq!(read_list(&ram), [(2, 0), (16, 0)], "the list shows the stack again");
        assert_eq!(keeper.count_at(&ram, 0), Some(2), "one unit sold");
        assert_eq!(keeper.count_at(&ram, 1), Some(1));
        // The last unit of the single sells the row away.
        ram[d::ITEM_LIST as usize - 0x7E_0000..][..2].copy_from_slice(&[2, 0]);
        ram[d::ITEM_COUNT as usize - 0x7E_0000] = 1;
        let events = keeper.sync(&ram, &labels);
        apply(&mut ram, &events);
        assert_eq!(read_list(&ram), [(2, 0)], "the sold single leaves the list");
        assert_eq!(keeper.count_at(&ram, 0), Some(2));
        assert_eq!(keeper.count_at(&ram, 1), None);
        // A list that is not the one the keeper wrote counts nothing: no count beside another object.
        ram[d::ITEM_LIST as usize - 0x7E_0000] = 5;
        assert_eq!(keeper.count_at(&ram, 0), None);
    }

    #[test]
    fn a_sale_waits_for_the_shops_removal_then_takes_one_unit_and_keeps_the_screens_stock() {
        let labels = Labels::default();
        let sidecar = Sidecar::empty();
        let mut ram = wram_with(&[2, 2, 2, 16], 0);
        let mut keeper = Keeper::new(Rules::default());
        let events = keeper.bind(&ram, &labels, None, &sidecar, true);
        apply(&mut ram, &events);
        // The shop took the count down and left the list as it was: in transit, the bag does not follow.
        ram[d::ITEM_COUNT as usize - 0x7E_0000] = 1;
        let events = keeper.sync_shop(&ram, &labels, true);
        assert!(events.is_empty(), "nothing is written while the sale runs");
        assert_eq!(keeper.bag().unwrap().units_of(2), 3);
        assert_eq!(
            keeper.bag().unwrap().units_of(16),
            1,
            "the last entry is not taken for the sold one"
        );
        assert_eq!([0, 1, 2].map(|row| keeper.stock_at(&ram, row)), [Some(2), Some(1), None]);
        // The shop took the sold entry out: one unit of the stack is gone, the row stays, and the shop's copy of
        // the list for its screen shows the rows again.
        ram[d::ITEM_LIST as usize - 0x7E_0000..][..2].copy_from_slice(&[16, 0]);
        let events = keeper.sync_shop(&ram, &labels, false);
        apply(&mut ram, &events);
        assert_eq!(keeper.bag().unwrap().units_of(2), 2);
        assert_eq!(read_list(&ram), [(2, 0), (16, 0)]);
        let stock = d::SHOP_STOCK as usize - 0x7E_0000;
        assert_eq!([ram[stock], ram[stock + 2]], [2, 16], "the shop's copy has both rows");
        assert_eq!(ram[d::SHOP_STOCK_COUNT as usize - 0x7E_0000], 2);
        // Only the frame after a sale writes it: the stock of a Buy list is not the bag's.
        ram[stock] = 9;
        let events = keeper.sync_shop(&ram, &labels, false);
        assert_eq!(events.len(), 0, "the stock of a Buy list is left alone");
        assert_eq!(ram[stock], 9);
    }

    #[test]
    fn a_pickup_is_drained_into_the_bag_and_the_list_keeps_its_projection() {
        let labels = Labels::default();
        let mut ram = wram_with(&[2], 0);
        let mut keeper = Keeper::new(Rules::default());
        let events = keeper.bind(&ram, &labels, None, &Sidecar::empty(), true);
        apply(&mut ram, &events);
        // The original adds a Bulma (a second entry) and a Scouter.
        ram[d::ITEM_LIST as usize - 0x7E_0000 + 2] = 2;
        ram[d::ITEM_LIST as usize - 0x7E_0000 + 4] = 16;
        ram[d::ITEM_COUNT as usize - 0x7E_0000] = 3;
        let events = keeper.sync(&ram, &labels);
        apply(&mut ram, &events);
        assert_eq!(keeper.bag().unwrap().units_of(2), 2);
        assert_eq!(keeper.bag().unwrap().stacks().len(), 2);
        assert_eq!(read_list(&ram), [(2, 0), (16, 0)], "the second Bulma is merged");
    }

    #[test]
    fn a_use_takes_one_unit_from_the_stack_the_list_showed_first() {
        let labels = Labels::default();
        let mut ram = wram_with(&[2, 16], 0);
        let mut keeper = Keeper::new(Rules::default());
        let events = keeper.bind(&ram, &labels, None, &Sidecar::empty(), true);
        apply(&mut ram, &events);
        keeper.bag.as_mut().unwrap().add(2, 0, Class::of(2, false)).unwrap();
        let events = keeper.sync(&ram, &labels);
        apply(&mut ram, &events);
        let staged = keeper.bag().unwrap().stacks()[0].id;
        let events = keeper.stage(&ram, &labels, staged);
        apply(&mut ram, &events);
        assert_eq!(read_list(&ram)[0].0, 2, "the staged stack is the first row");
        // The original's use removes row 0.
        ram[d::ITEM_LIST as usize - 0x7E_0000] = 16;
        ram[d::ITEM_COUNT as usize - 0x7E_0000] = 1;
        let events = keeper.sync(&ram, &labels);
        apply(&mut ram, &events);
        assert_eq!(keeper.bag().unwrap().units_of(2), 1, "one Bulma was used");
        assert_eq!(keeper.bag().unwrap().units_of(16), 1);
    }

    #[test]
    fn a_full_bag_writes_back_the_list_without_the_unit_it_cannot_take() {
        let labels = Labels::default();
        let rules = Rules { slots: 1, stack: 99 };
        let mut ram = wram_with(&[2], 0);
        let mut keeper = Keeper::new(rules);
        let events = keeper.bind(&ram, &labels, None, &Sidecar::empty(), true);
        apply(&mut ram, &events);
        ram[d::ITEM_LIST as usize - 0x7E_0000 + 2] = 16;
        ram[d::ITEM_COUNT as usize - 0x7E_0000] = 2;
        let events = keeper.sync(&ram, &labels);
        apply(&mut ram, &events);
        assert_eq!(keeper.bag().unwrap().stacks().len(), 1, "the Scouter has no slot");
        assert_eq!(read_list(&ram), [(2, 0)], "and the list does not show it");
    }

    /// Sets the state word of list entry `index` in work RAM.
    fn set_extra(ram: &mut [u8], index: usize, extra: u16) {
        let at = EXTRA as usize - 0x7E_0000 + 2 * index;
        ram[at..at + 2].copy_from_slice(&extra.to_le_bytes());
    }

    #[test]
    fn two_fresh_porunga_are_one_stack_and_a_used_wish_splits_it_in_the_list() {
        let labels = Labels::default();
        let mut ram = wram_with(&[15, 15], 0);
        set_extra(&mut ram, 0, 0x0300);
        set_extra(&mut ram, 1, 0x0300);
        let mut keeper = Keeper::new(Rules::default());
        let events = keeper.bind(&ram, &labels, None, &Sidecar::empty(), true);
        apply(&mut ram, &events);
        assert_eq!(keeper.bag().unwrap().stacks().len(), 1, "two fresh Porunga are one stack");
        assert_eq!(keeper.bag().unwrap().units_of(15), 2);
        assert_eq!(read_list(&ram), [(15, 0x0300)], "the list shows the stack as one entry");
        // The original uses one wish: the entry's state word goes to two wishes left.
        set_extra(&mut ram, 0, 0x0200);
        let events = keeper.sync(&ram, &labels);
        apply(&mut ram, &events);
        let bag = keeper.bag().unwrap();
        assert_eq!(bag.stacks().len(), 2, "one unit takes the new state, the rest keep the old");
        assert_eq!(bag.units_of(15), 2);
        assert_eq!(read_list(&ram), [(15, 0x0300), (15, 0x0200)], "the list shows both stacks");
        let mut sidecar = Sidecar::empty();
        sidecar.store(0, 7, bag);
        let back = Sidecar::from_bytes(&sidecar.to_bytes()).unwrap();
        assert_eq!(back.bag_for(0, 7), Some(bag), "the sidecar keeps both stacks");
        assert!(keeper.sync(&ram, &labels).is_empty(), "nothing changed since");
    }

    #[test]
    fn a_bag_is_not_bound_before_the_game_has_a_list_to_keep() {
        let labels = Labels::default();
        let ram = wram_with(&[], 0);
        let mut keeper = Keeper::new(Rules::default());
        assert_eq!(keeper.bind(&ram, &labels, None, &Sidecar::empty(), false).len(), 0);
        assert!(!keeper.bound());
    }

    #[test]
    fn the_recorded_bag_binds_without_the_save() {
        let labels = Labels::default();
        let mut bag = Bag::new(Rules::default());
        bag.add(33, 0, Class::of(33, false)).unwrap();
        let ram = wram_with(&[], 0);
        let mut keeper = Keeper::new(Rules::default());
        let writes = keeper.bind_recorded(&bag.to_bytes(), &ram, &labels).unwrap();
        assert_eq!(keeper.bag(), Some(&bag));
        assert_eq!(writes.len(), 3, "the list of the one Dragon Ball is written");
    }

    /// A battery save whose slot 0 is a good save of the list `objects` (state words zero) and `zeni`.
    fn sram_with_slot(objects: &[u8], zeni: u16) -> Vec<u8> {
        let mut sram = vec![0_u8; ssd_save::SRAM_SIZE];
        let base = SLOT_BASES[0];
        let page = base + IMAGE_LEN;
        sram[page + PAGE_COUNT] = objects.len() as u8;
        for (index, &object) in objects.iter().enumerate() {
            sram[page + 2 * index] = object;
        }
        sram[page + PAGE_ZENI..][..2].copy_from_slice(&zeni.to_le_bytes());
        sram[base + ssd_save::MARK_OFFSET..][..ssd_save::MARK.len()]
            .copy_from_slice(&ssd_save::MARK);
        let bytes: [u8; ssd_save::SLOT_LEN] =
            sram[base..base + ssd_save::SLOT_LEN].try_into().expect("a slot");
        let at = base + CHECKSUM_OFFSET;
        sram[at..at + 2].copy_from_slice(&ssd_save::checksum(&bytes).to_le_bytes());
        sram
    }

    /// One frame of the driver's keeping: the bag of a run that is over is let go, then a bind while there is no bag
    /// (`fresh` as the driver computes it), else a sync; the writes go into work RAM.
    fn keep(
        keeper: &mut Keeper,
        ram: &mut [u8],
        sram: Option<&[u8]>,
        sidecar: &Sidecar,
        fresh: bool,
    ) {
        let labels = Labels::default();
        keeper.follow_run(ram);
        let events = if keeper.bound() {
            keeper.sync(ram, &labels)
        } else {
            keeper.bind(ram, &labels, sram, sidecar, fresh)
        };
        apply(ram, &events);
    }

    /// What the loader leaves of slot `slot` of `sram` in work RAM besides the save itself: the slot and its checksum.
    fn set_loaded(ram: &mut [u8], sram: &[u8], slot: u8) {
        ram[0x0D8E] = slot;
        ram[0x01FE..0x0200].copy_from_slice(&checksum_of(sram, slot).to_le_bytes());
    }

    fn set_mode(ram: &mut [u8], mode: u8) {
        ram[d::GAME_MODE as usize - 0x7E_0000] = mode;
    }

    /// The units of the bag for `objects`, in the same order.
    fn units(keeper: &Keeper, objects: &[u8]) -> Vec<u32> {
        let bag = keeper.bag().expect("a bag");
        objects.iter().map(|&object| bag.units_of(object)).collect()
    }

    #[test]
    fn game_over_then_the_boot_then_continue_keeps_the_bag_of_the_save() {
        // Gohan (one card) and two of another stack, a save the run is bound to.
        let sram = sram_with_slot(&[26, 2, 2], 40);
        let sidecar = Sidecar::empty();
        let mut ram = wram_with(&[26, 2, 2], 40);
        set_loaded(&mut ram, &sram, 0);
        let mut keeper = Keeper::new(Rules::default());
        keep(&mut keeper, &mut ram, Some(&sram), &sidecar, false);
        assert_eq!(units(&keeper, &[26, 2]), [1, 2], "the run is bound to the save");
        // The battle is lost: the Game Over screen is up with the list as it was.
        set_mode(&mut ram, GAME_OVER_MODE);
        keep(&mut keeper, &mut ram, Some(&sram), &sidecar, false);
        assert_eq!(units(&keeper, &[26, 2]), [1, 2], "the screen changes nothing");
        // A button: the boot clears the list and the money and shows the title.
        ram[d::ITEM_COUNT as usize - 0x7E_0000] = 0;
        set_mode(&mut ram, 0);
        keep(&mut keeper, &mut ram, Some(&sram), &sidecar, false);
        assert!(!keeper.bound(), "the run is over: the bag is let go");
        keep(&mut keeper, &mut ram, Some(&sram), &sidecar, false);
        assert!(!keeper.bound(), "the title has no list to bind");
        // Continue of the same slot: the game copies the save into work RAM.
        ram = wram_with(&[26, 2, 2], 40);
        set_loaded(&mut ram, &sram, 0);
        keep(&mut keeper, &mut ram, Some(&sram), &sidecar, false);
        assert_eq!(units(&keeper, &[26, 2]), [1, 2], "the bag is what the save holds");
        assert_eq!(read_list(&ram), [(26, 0), (2, 0)], "and so is the list");
        assert_eq!(keeper.bound_save().map(|(slot, _)| slot), Some(0));
    }

    #[test]
    fn game_over_then_the_boot_then_a_new_game_starts_with_its_own_bag() {
        // A run on the save (Gohan, two Bulmas), then lost.
        let sram = sram_with_slot(&[26, 2, 2], 0);
        let sidecar = Sidecar::empty();
        let mut ram = wram_with(&[26, 2, 2], 0);
        set_loaded(&mut ram, &sram, 0);
        let mut keeper = Keeper::new(Rules::default());
        keep(&mut keeper, &mut ram, Some(&sram), &sidecar, false);
        set_mode(&mut ram, GAME_OVER_MODE);
        keep(&mut keeper, &mut ram, Some(&sram), &sidecar, false);
        ram[d::ITEM_COUNT as usize - 0x7E_0000] = 0;
        set_mode(&mut ram, 0);
        keep(&mut keeper, &mut ram, Some(&sram), &sidecar, false);
        // New Game: the field with the new game's list (a Scouter), not the old run's cards.
        ram = wram_with(&[16], 0);
        keep(&mut keeper, &mut ram, Some(&sram), &sidecar, true);
        assert_eq!(
            units(&keeper, &[16, 26, 2]),
            [1, 0, 0],
            "no card of the lost run is carried over"
        );
        assert_eq!(keeper.bound_save(), None, "the new game is bound to no save yet");
    }

    fn set_scene(ram: &mut [u8], state: u8, scene: u8) {
        ram[d::STATE_1648 as usize - 0x7E_0000] = state;
        ram[d::SCENE_ID as usize - 0x7E_0000] = scene;
    }

    #[test]
    fn losing_the_practice_fight_is_no_game_over_and_keeps_the_bag() {
        // Gohan (one card) and two of another stack, a save the run is bound to.
        let sram = sram_with_slot(&[26, 2, 2], 40);
        let sidecar = Sidecar::empty();
        let mut ram = wram_with(&[26, 2, 2], 40);
        set_loaded(&mut ram, &sram, 0);
        let mut keeper = Keeper::new(Rules::default());
        keep(&mut keeper, &mut ram, Some(&sram), &sidecar, false);
        // Piccolo's practice fight in the cave is lost: mode `$0D` in the practice scene, and the story goes on.
        set_scene(&mut ram, SCENE_UNDER_WAY, PRACTICE_SCENE);
        set_mode(&mut ram, GAME_OVER_MODE);
        keep(&mut keeper, &mut ram, Some(&sram), &sidecar, false);
        assert!(keeper.bound(), "no Game Over: the run goes on");
        // The scene moves on while the mode stays `$0D`, and the keeper keeps the list: a Scouter is picked up.
        set_scene(&mut ram, 0, 0x14);
        let count = read_list(&ram).len();
        ram[d::ITEM_LIST as usize - 0x7E_0000 + 2 * count] = 16;
        ram[d::ITEM_COUNT as usize - 0x7E_0000] = count as u8 + 1;
        keep(&mut keeper, &mut ram, Some(&sram), &sidecar, false);
        assert_eq!(
            units(&keeper, &[26, 2, 16]),
            [1, 2, 1],
            "the list is kept while the mode stays"
        );
        // The next battle starts: the bag is still the run's.
        set_mode(&mut ram, 2);
        keep(&mut keeper, &mut ram, Some(&sram), &sidecar, false);
        assert!(keeper.bound(), "the first frame of the next battle keeps the bag");
        assert_eq!(units(&keeper, &[26, 2, 16]), [1, 2, 1]);
        assert_eq!(keeper.bound_save().map(|(slot, _)| slot), Some(0), "and its save");
    }

    #[test]
    fn a_lost_battle_in_another_scene_is_still_a_game_over() {
        for (state, scene) in [(SCENE_UNDER_WAY, 0x05), (0, PRACTICE_SCENE), (0, 0)] {
            let sram = sram_with_slot(&[26, 2, 2], 40);
            let sidecar = Sidecar::empty();
            let mut ram = wram_with(&[26, 2, 2], 40);
            set_loaded(&mut ram, &sram, 0);
            let mut keeper = Keeper::new(Rules::default());
            keep(&mut keeper, &mut ram, Some(&sram), &sidecar, false);
            set_scene(&mut ram, state, scene);
            set_mode(&mut ram, GAME_OVER_MODE);
            keep(&mut keeper, &mut ram, Some(&sram), &sidecar, false);
            // The screen is up for a while: a scene that starts under it does not make it a practice fight.
            set_scene(&mut ram, SCENE_UNDER_WAY, PRACTICE_SCENE);
            keep(&mut keeper, &mut ram, Some(&sram), &sidecar, false);
            ram[d::ITEM_COUNT as usize - 0x7E_0000] = 0;
            set_mode(&mut ram, 0);
            keep(&mut keeper, &mut ram, Some(&sram), &sidecar, false);
            assert!(!keeper.bound(), "state {state:#04X}, scene {scene:#04X}: the run is over");
        }
    }

    /// The game's own item changes: `object` is added at the end of the list, or its first entry is taken out.
    fn gain(ram: &mut [u8], object: u8) {
        let count = read_list(ram).len();
        ram[d::ITEM_LIST as usize - 0x7E_0000 + 2 * count] = object;
        ram[d::ITEM_COUNT as usize - 0x7E_0000] = count as u8 + 1;
    }

    fn lose(ram: &mut [u8], object: u8) {
        let mut list = read_list(ram);
        let at = list.iter().position(|&(id, _)| id == object).expect("an entry of the object");
        list.remove(at);
        for (index, &(id, _)) in list.iter().enumerate() {
            ram[d::ITEM_LIST as usize - 0x7E_0000 + 2 * index] = id;
        }
        ram[d::ITEM_COUNT as usize - 0x7E_0000] = list.len() as u8;
    }

    #[test]
    fn a_list_back_to_the_saved_one_is_a_use_and_a_find_and_not_a_load() {
        let sram = sram_with_slot(&[2, 3], 40);
        let sidecar = Sidecar::empty();
        let run = || {
            let mut ram = wram_with(&[2, 3], 40);
            set_loaded(&mut ram, &sram, 0);
            let mut keeper = Keeper::new(Rules::default());
            keep(&mut keeper, &mut ram, Some(&sram), &sidecar, false);
            (ram, keeper)
        };
        // A 9 is won and used: the list is the saved one again, and the 9 is gone.
        let (mut ram, mut keeper) = run();
        gain(&mut ram, 9);
        keep(&mut keeper, &mut ram, Some(&sram), &sidecar, false);
        assert_eq!(units(&keeper, &[9]), [1]);
        lose(&mut ram, 9);
        keep(&mut keeper, &mut ram, Some(&sram), &sidecar, false);
        assert_eq!(units(&keeper, &[2, 3, 9]), [1, 1, 0], "the 9 was used");
        assert_eq!(read_list(&ram), [(2, 0), (3, 0)]);
        // The last 3 is used and another is won: the list is the saved one again, with the new 3.
        let (mut ram, mut keeper) = run();
        lose(&mut ram, 3);
        keep(&mut keeper, &mut ram, Some(&sram), &sidecar, false);
        assert_eq!(units(&keeper, &[3]), [0]);
        gain(&mut ram, 3);
        keep(&mut keeper, &mut ram, Some(&sram), &sidecar, false);
        assert_eq!(units(&keeper, &[2, 3]), [1, 1], "the new 3 is in the bag");
    }

    #[test]
    fn continue_binds_after_the_yes_and_not_the_saves_its_list_passes_through() {
        // A save of the original's own list, with two rows of the same object: the bag stacks them.
        let sram = sram_with_slot(&[2, 2, 3], 40);
        let sidecar = Sidecar::empty();
        let mut keeper = Keeper::new(Rules::default());
        let load = |mode: u8, step: u8| {
            let mut ram = wram_with(&[2, 2, 3], 40);
            set_loaded(&mut ram, &sram, 0);
            set_mode(&mut ram, mode);
            ram[CONTINUE_STEP as usize - 0x7E_0000] = step;
            ram
        };
        // "Which slot?" loads the slots to draw them, and "Load game?" loads the one chosen, twice with its Yes.
        for (mode, step) in [(CONTINUE_MODE, 0), (CONTINUE_MODE | 0x80, 1), (QUESTION_MODE, 2)] {
            let mut ram = load(mode, step);
            keep(&mut keeper, &mut ram, Some(&sram), &sidecar, false);
            assert!(!keeper.bound(), "mode {mode:#04X}, step {step}: no run yet");
            assert_eq!(read_list(&ram).len(), 3, "and the list is left as it is");
        }
        let mut ram = load(0, 0);
        keep(&mut keeper, &mut ram, Some(&sram), &sidecar, false);
        assert_eq!(units(&keeper, &[2, 3]), [2, 1]);
        assert_eq!(read_list(&ram), [(2, 0), (3, 0)]);
        // A map mode of the game with the same number as the question's keeps the run.
        set_mode(&mut ram, QUESTION_MODE);
        keep(&mut keeper, &mut ram, Some(&sram), &sidecar, false);
        assert_eq!(units(&keeper, &[2, 3]), [2, 1]);
    }

    #[test]
    fn the_title_ends_the_run_without_a_game_over_too() {
        // The end of a chapter and the endings go back to the boot with no Game Over.
        let sram = sram_with_slot(&[26, 2, 2], 0);
        let sidecar = Sidecar::empty();
        let mut ram = wram_with(&[26, 2, 2], 0);
        let mut keeper = Keeper::new(Rules::default());
        keep(&mut keeper, &mut ram, Some(&sram), &sidecar, true);
        assert_eq!((keeper.bound(), keeper.bound_save()), (true, None), "a new game");
        ram = wram_with(&[], 0);
        set_mode(&mut ram, TITLE_MODE);
        keep(&mut keeper, &mut ram, Some(&sram), &sidecar, false);
        assert!(!keeper.bound(), "the title has no run");
        ram = wram_with(&[16], 0);
        keep(&mut keeper, &mut ram, Some(&sram), &sidecar, true);
        assert_eq!(units(&keeper, &[16, 26, 2]), [1, 0, 0], "the next new game has its own bag");
    }

    #[test]
    fn a_load_under_a_replays_bag_is_no_change_of_the_bag() {
        let labels = Labels::default();
        let mut bag = Bag::new(Rules::default());
        for object in [2, 2, 3] {
            bag.add(object, 0, Class::of(object, false)).unwrap();
        }
        let sram = sram_with_slot(&[2, 2, 3], 40);
        let mut ram = wram_with(&[2, 3], 40);
        let mut keeper = Keeper::new(Rules::default());
        keeper.bind_recorded(&bag.to_bytes(), &ram, &labels).unwrap();
        ram = wram_with(&[2, 2, 3], 40);
        set_loaded(&mut ram, &sram, 0);
        keep(&mut keeper, &mut ram, Some(&sram), &Sidecar::empty(), false);
        assert_eq!(keeper.bag(), Some(&bag), "the replay binds the bag of that load itself");
        assert_eq!(read_list(&ram), [(2, 0), (3, 0)]);
    }

    #[test]
    fn a_game_over_of_a_run_without_a_bag_leaves_the_next_bind_alone() {
        let sidecar = Sidecar::empty();
        let mut ram = wram_with(&[], 0);
        let mut keeper = Keeper::new(Rules::default());
        set_mode(&mut ram, GAME_OVER_MODE);
        keep(&mut keeper, &mut ram, None, &sidecar, false);
        set_mode(&mut ram, 0);
        keep(&mut keeper, &mut ram, None, &sidecar, false);
        ram = wram_with(&[16], 0);
        keep(&mut keeper, &mut ram, None, &sidecar, true);
        assert_eq!(units(&keeper, &[16]), [1]);
    }
}
