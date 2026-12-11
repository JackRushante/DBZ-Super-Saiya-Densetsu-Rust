//! A way over a pack map for the play tests: a breadth-first search on the map's open ground ([`ssd_mod::home::open_quarters`]),
//! 8 pixels a step, around the people standing on it and the doors that are not the way wanted. The play walks it with the
//! pad, so a way the search finds and the game refuses shows as a test that gets stuck.

#![allow(dead_code)]

use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// The pixels of one step of a way.
pub const STEP: u16 = 8;

/// `[x, y, width, height]` in the leader's pixels.
pub type Rect = [u16; 4];

pub fn inside([x, y, width, height]: Rect, at: (u16, u16)) -> bool {
    (x..x.saturating_add(width)).contains(&at.0) && (y..y.saturating_add(height)).contains(&at.1)
}

struct Ground {
    width: usize,
    open: Vec<bool>,
    people: Vec<(u16, u16)>,
    doors: Vec<Rect>,
}

pub struct Nav {
    maps: BTreeMap<u8, Ground>,
}

impl Nav {
    /// The ground of the maps of `pack` in the session of `chapter`.
    pub fn new(rom: &[u8], pack: &ssd_mod::Pack, chapter: Option<&str>) -> Self {
        let doors: Vec<_> = pack
            .session_triggers(chapter)
            .flat_map(|entry| pack.doors(entry).unwrap().unwrap_or_default())
            .collect();
        let mut maps = BTreeMap::new();
        for entry in pack.manifest.map.iter().filter(|e| ssd_mod::applies(&e.chapters, chapter)) {
            let Some(map) = pack.map(entry).unwrap() else { continue };
            let open = ssd_mod::home::session_open_quarters(rom, pack, chapter, entry.id);
            let Some((width, open)) = open else {
                continue;
            };
            let people = map.objects.iter().map(|o| (o.x, o.y)).collect();
            let doors = doors.iter().filter(|d| d.map == entry.id).map(|d| d.rect).collect();
            maps.insert(entry.id, Ground { width, open, people, doors });
        }
        Self { maps }
    }

    /// The doors of `map`.
    pub fn doors(&self, map: u8) -> &[Rect] {
        &self.maps[&map].doors
    }

    /// The places of the way from `from` into `goal`, a step apart; `None` when there is none. `shut` are places a walk
    /// was stopped at.
    pub fn way(
        &self,
        map: u8,
        from: (u16, u16),
        goal: Rect,
        shut: &BTreeSet<(u16, u16)>,
    ) -> Option<Vec<(u16, u16)>> {
        let ground = &self.maps[&map];
        // First with a cell of room all round (the party's feet), then with the leader's own quarter only.
        ground.search(from, goal, shut, true).or_else(|| ground.search(from, goal, shut, false))
    }
}

impl Ground {
    fn quarter(&self, x: u16, y: u16) -> bool {
        let (x, y) = (usize::from(x / STEP), usize::from(y / STEP));
        x < self.width && self.open.get(y * self.width + x) == Some(&true)
    }

    fn free(&self, at: (u16, u16), goal: Rect, roomy: bool) -> bool {
        let (x, y) = at;
        if x < STEP || y < STEP {
            return false;
        }
        let ground = if roomy && !inside(goal, at) {
            [(x - STEP, y - STEP), (x, y - STEP), (x - STEP, y), (x, y)]
                .iter()
                .all(|&(x, y)| self.quarter(x, y))
        } else {
            self.quarter(x, y)
        };
        let person = self.people.iter().any(|&(px, py)| px.abs_diff(x) < 16 && py.abs_diff(y) < 16);
        // A door that is not the way wanted is walked round.
        let door = self.doors.iter().any(|&door| door != goal && inside(door, at));
        ground && !person && !door
    }

    fn search(
        &self,
        from: (u16, u16),
        goal: Rect,
        shut: &BTreeSet<(u16, u16)>,
        roomy: bool,
    ) -> Option<Vec<(u16, u16)>> {
        let start = ((from.0 + STEP / 2) / STEP * STEP, (from.1 + STEP / 2) / STEP * STEP);
        let mut came: BTreeMap<(u16, u16), (u16, u16)> = BTreeMap::new();
        let mut next = VecDeque::from([start]);
        came.insert(start, start);
        while let Some(at) = next.pop_front() {
            // The start is rounded to the grid: it ends the way only when the party itself is inside the goal.
            if inside(goal, at) && (at != start || inside(goal, from)) {
                let mut way = vec![at];
                let mut back = at;
                while back != start {
                    back = came[&back];
                    way.push(back);
                }
                way.reverse();
                return Some(way);
            }
            let around = [
                (at.0.wrapping_sub(STEP), at.1),
                (at.0 + STEP, at.1),
                (at.0, at.1.wrapping_sub(STEP)),
                (at.0, at.1 + STEP),
            ];
            for to in around {
                if to.0 < 4096 && to.1 < 4096 && !came.contains_key(&to) && !shut.contains(&to) {
                    // A place the party stands on already is left whatever its room.
                    if self.free(to, goal, roomy) {
                        came.insert(to, at);
                        next.push_back(to);
                    }
                }
            }
        }
        None
    }
}
