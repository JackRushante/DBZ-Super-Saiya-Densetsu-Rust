//! `mod-pose-cuts <art folder> --pack <installed HD pack> [--likes <file>]`: the pose variants of the poses that are a cut of a pose
//! that already has one (`docs/mods/art.md`, "Cut poses").
//!
//! The game draws a fighter who crosses the edge of the screen with the pieces that are on it, and the HD art index
//! holds those cut poses as poses of their own. A set of variants drawn for the whole poses then misses them, and the
//! fighter shows the art of the unit it borrows its picture from while it flies in or out. A cut pose needs no art of
//! its own: when the console's silhouette of a pose is exactly a window of a covered pose's, with everything outside
//! the window past one straight edge, its variant is the same window of the covered pose's variant.
//!
//! Some poses are not an exact window of another, yet need no art of their own either: the capture left another
//! sprite's pieces on them, or they differ from a covered pose by a few pixels. The `--likes` file names them one by
//! one, each with the covered pose it is drawn as and its place in it.
//!
//! The art folder is the one `tools/mods/story-art.py` reads: `variants/index.json` and the pictures. The command adds
//! the cut variants to both (replacing the ones it made before). The pictures are derived from the game: the folder
//! must be outside the repository or ignored by git.

use anyhow::{Context, bail};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

/// The fewest opaque pixels of a cut pose: fewer fit into too many silhouettes.
const MIN_OPAQUE: usize = 20;
/// The art pixels to a game pixel.
const SCALE: usize = 4;
/// What the names of the poses of no unit begin with: pieces the capture of the art found on their own.
const PIECES: [&str; 2] = ["noartfix-", "gapfill-fighter-"];
/// What the files the command writes begin with.
const PREFIX: &str = "cut-";

/// The console's silhouette of a pose.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mask {
    pub width: usize,
    pub height: usize,
    pub opaque: Vec<bool>,
}

impl Mask {
    fn at(&self, x: usize, y: usize) -> bool {
        self.opaque[y * self.width + x]
    }

    fn count(&self) -> usize {
        self.opaque.iter().filter(|&&on| on).count()
    }

    /// The silhouette with `margin` empty pixels on each side.
    fn grown(&self, margin: usize) -> Self {
        let (width, height) = (self.width + 2 * margin, self.height + 2 * margin);
        let opaque = (0..width * height)
            .map(|n| {
                let x = (n % width).checked_sub(margin).filter(|&x| x < self.width);
                let y = (n / width).checked_sub(margin).filter(|&y| y < self.height);
                x.zip(y).is_some_and(|(x, y)| self.at(x, y))
            })
            .collect();
        Self { width, height, opaque }
    }

    /// The sides (left, right, top, bottom) of the window of `size` at `(dx, dy)` that have opaque pixels past them.
    fn past_sides(&self, (dx, dy): (usize, usize), (width, height): (usize, usize)) -> [bool; 4] {
        let mut found = [false; 4];
        for n in (0..self.opaque.len()).filter(|&n| self.opaque[n]) {
            let (x, y) = (n % self.width, n / self.width);
            found[0] |= x < dx;
            found[1] |= x >= dx + width;
            found[2] |= y < dy;
            found[3] |= y >= dy + height;
        }
        found
    }

    /// Whether the window of `part`'s size at `(dx, dy)` is `part`, and what is opaque outside it lies past one of its
    /// edges: the part is this pose cut along a straight line.
    fn cuts_to(&self, part: &Self, (dx, dy): (usize, usize)) -> bool {
        let inside = (0..part.height)
            .all(|y| (0..part.width).all(|x| self.at(dx + x, dy + y) == part.at(x, y)));
        if !inside {
            return false;
        }
        // For each edge of the window: whether all that is outside the window is past it.
        let mut past = [true; 4];
        for y in 0..self.height {
            for x in 0..self.width {
                let within =
                    (dx..dx + part.width).contains(&x) && (dy..dy + part.height).contains(&y);
                if self.at(x, y) && !within {
                    past[0] &= x < dx;
                    past[1] &= x >= dx + part.width;
                    past[2] &= y < dy;
                    past[3] &= y >= dy + part.height;
                }
            }
        }
        past.contains(&true)
    }
}

/// The pose of `wholes` that `part` is a cut of, and where its window is: the one of which the part shows the most (the
/// first by name among equals). `None` for a part of fewer than [`MIN_OPAQUE`] pixels.
pub fn find_cut<'a>(
    part: &Mask,
    wholes: impl IntoIterator<Item = (&'a str, &'a Mask)>,
) -> Option<(&'a str, usize, usize)> {
    let shown = part.count();
    if shown < MIN_OPAQUE {
        return None;
    }
    let mut best: Option<(usize, &str, usize, usize)> = None;
    for (name, whole) in wholes {
        let size = whole.count();
        // (a larger whole shows less of itself in the part)
        if best.is_some_and(|(least, ..)| size >= least)
            || whole.width < part.width
            || whole.height < part.height
        {
            continue;
        }
        let place = (0..=whole.height - part.height)
            .flat_map(|dy| (0..=whole.width - part.width).map(move |dx| (dx, dy)))
            .find(|&place| whole.cuts_to(part, place));
        if let Some((dx, dy)) = place {
            best = Some((size, name, dx, dy));
        }
    }
    best.map(|(_, name, dx, dy)| (name, dx, dy))
}

/// One entry of the art folder's `variants/index.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub art: String,
    pub file: String,
    pub set: String,
    pub when: String,
    /// The art pixels the picture is grown by on each side of the pose's box (`docs/mods/art.md`).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub margin: u32,
    /// The other fields of the entry (`chapters`), kept as they are.
    #[serde(flatten)]
    pub other: serde_json::Map<String, serde_json::Value>,
}

// (the signature serde's `skip_serializing_if` calls)
#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_zero(margin: &u32) -> bool {
    *margin == 0
}

/// The family of a pose: its name without the number, and without the unit a gallery pose was captured on
/// (`gallery-enemy-frieza-u54-005` and `gallery-enemy-frieza-u100-029` are of `gallery-enemy-frieza`).
fn family(art: &str) -> &str {
    let number = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    let stem = match art.rsplit_once('-') {
        Some((stem, last)) if number(last) => stem,
        _ => return art,
    };
    match stem.rsplit_once('-') {
        Some((stem, unit)) if unit.strip_prefix('u').is_some_and(number) => stem,
        _ => stem,
    }
}

/// A cut variant to make: the pose `art` of the set `set`, the window at `(x, y)` of the variant of `whole` (past the
/// whole's edge the window is transparent).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cut {
    pub art: String,
    pub set: String,
    pub when: String,
    pub whole: String,
    pub x: i32,
    pub y: i32,
    /// The sides (left, right, top, bottom) the pose is cut along: the whole has pixels past that edge of the window.
    /// The cut variant's margin is clear there. None for a pose of the `--likes` file.
    pub cut: [bool; 4],
}

/// The cut variants that `entries` lack among the poses of `masks`, for the battle sets. A set takes the poses of a
/// family it covers more of than any other set with its condition (two sets of Goku, both `always`, share a family). A
/// set for one unit also takes the unnamed pieces ([`PIECES`]): its variants are drawn on that unit alone.
pub fn plan(entries: &[Entry], masks: &BTreeMap<String, Mask>) -> Vec<Cut> {
    // The poses each set covers, by set and condition.
    let mut sets: BTreeMap<(&str, &str), BTreeSet<&str>> = BTreeMap::new();
    for entry in entries {
        sets.entry((&entry.set, &entry.when)).or_default().insert(&entry.art);
    }
    sets.retain(|_, arts| {
        arts.iter().any(|art| art.starts_with("battle-") || art.starts_with("gallery-"))
    });
    let covered = |arts: &BTreeSet<&str>, wanted: &str| {
        arts.iter().filter(|art| family(art) == wanted).count()
    };
    let mut taken: BTreeSet<(&str, &str)> =
        entries.iter().map(|e| (e.art.as_str(), e.when.as_str())).collect();
    let mut cuts = Vec::new();
    for (&(set, when), arts) in &sets {
        for (art, mask) in masks {
            let kin = family(art);
            let named = (kin.starts_with("battle-") || kin.starts_with("gallery-"))
                && covered(arts, kin) > 0
                && sets
                    .iter()
                    .filter(|((_, other), _)| *other == when)
                    .all(|(_, others)| covered(others, kin) <= covered(arts, kin));
            let piece = when != "always" && PIECES.iter().any(|name| art.starts_with(name));
            if !(named || piece) || taken.contains(&(art.as_str(), when)) {
                continue;
            }
            let wholes = arts.iter().filter_map(|&name| masks.get(name).map(|whole| (name, whole)));
            if let Some((whole, x, y)) = find_cut(mask, wholes) {
                taken.insert((art, when));
                let sides = masks[whole].past_sides((x, y), (mask.width, mask.height));
                cuts.push(Cut {
                    art: art.clone(),
                    set: set.to_owned(),
                    when: when.to_owned(),
                    whole: whole.to_owned(),
                    x: x as i32,
                    y: y as i32,
                    cut: sides,
                });
            }
        }
    }
    cuts
}

/// One pose of the `--likes` file: `pose` is drawn as the variant of `of` that holds under `when`, its top left
/// corner at `at` in `of`'s box, in game pixels.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Like {
    pub pose: String,
    pub of: String,
    pub when: String,
    pub at: [i32; 2],
}

/// The poses of a `--likes` file (`[[like]]` tables).
///
/// # Errors
///
/// A file that is not such a list.
pub fn likes(text: &str) -> anyhow::Result<Vec<Like>> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct File {
        like: Vec<Like>,
    }
    Ok(toml::from_str::<File>(text)?.like)
}

/// The likes whose pose is not one of `cuts` under its condition. An exact cut wins over a like, which only says what
/// the pose looks most like: another HD pack may hold the covered pose that the like was written for the want of.
pub fn not_cut(likes: Vec<Like>, cuts: &[Cut]) -> Vec<Like> {
    let is_cut = |like: &Like| cuts.iter().any(|cut| cut.art == like.pose && cut.when == like.when);
    likes.into_iter().filter(|like| !is_cut(like)).collect()
}

/// The variants that `likes` name, each in the set of the variant it is taken from, and how many likes were skipped
/// because no variant of the folder holds under their condition.
///
/// # Errors
///
/// A pose that has a variant already, or a covered pose that has none, under the same condition.
pub fn named(entries: &[Entry], likes: &[Like]) -> anyhow::Result<(Vec<Cut>, usize)> {
    let of = |art: &str, when: &str| entries.iter().find(|e| e.art == art && e.when == when);
    let here = |like: &&Like| entries.iter().any(|e| e.when == like.when);
    let skipped = likes.iter().filter(|like| !here(like)).count();
    let cuts = likes
        .iter()
        .filter(here)
        .map(|like| {
            anyhow::ensure!(
                of(&like.pose, &like.when).is_none(),
                "`{}` has a variant for `{}` already",
                like.pose,
                like.when
            );
            let whole = of(&like.of, &like.when)
                .with_context(|| format!("`{}` has no variant for `{}`", like.of, like.when))?;
            Ok(Cut {
                art: like.pose.clone(),
                set: whole.set.clone(),
                when: like.when.clone(),
                whole: like.of.clone(),
                x: like.at[0],
                y: like.at[1],
                cut: [false; 4],
            })
        })
        .collect::<anyhow::Result<Vec<_>>>()?;
    Ok((cuts, skipped))
}

/// The group of a pose: its name without the number.
fn group(art: &str) -> &str {
    art.rsplit_once('-').map_or(art, |(stem, _)| stem)
}

/// What a unit of the packs is still drawn without: a close-up of its own, or poses of the families it has art for
/// that have no variant, which the game then shows in the art of the unit it borrows its picture from.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Gaps {
    pub no_close_up: bool,
    pub poses: Vec<String>,
}

/// The gaps of every unit that `variants` (the `(art, when)` of a pack's `[[pose_variant]]` entries) give art, among
/// the poses `objects` of the HD pack: every pose of each group (a name without its number, such as
/// `gallery-enemy-vegeta-u15`) of battle or gallery poses that the unit has variants for at least half of. A variant
/// that always holds covers a pose too. A unit with no gap is left out.
pub fn gaps<'a>(
    variants: &[(&str, &str)],
    objects: impl IntoIterator<Item = &'a str> + Clone,
) -> BTreeMap<String, Gaps> {
    let units: BTreeSet<&str> =
        variants.iter().map(|&(_, when)| when).filter(|when| when.starts_with("unit ")).collect();
    let has = |art: &str, when: &str| variants.contains(&(art, when));
    let mut found = BTreeMap::new();
    for unit in units {
        // The unit's groups of poses: those it has its own art for at least half of. A group it has a stray piece of
        // (a shared effect, a pose of another form of the borrowed fighter) is not its own.
        let mut groups: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
        for art in objects.clone() {
            if art.starts_with("battle-") || art.starts_with("gallery-") {
                let (covered, all) = groups.entry(group(art)).or_default();
                *covered += usize::from(has(art, unit));
                *all += 1;
            }
        }
        let gaps = Gaps {
            no_close_up: !has(ssd_hd::CLOSE_UP, unit),
            poses: objects
                .clone()
                .into_iter()
                .filter(|art| {
                    groups.get(group(art)).is_some_and(|&(covered, all)| covered * 2 >= all)
                })
                .filter(|art| !has(art, unit) && !has(art, "always"))
                .map(str::to_owned)
                .collect(),
        };
        if gaps != Gaps::default() {
            found.insert(unit.to_owned(), gaps);
        }
    }
    found
}

/// `mod-art-audit <pack folder> --pack <installed HD pack>`: [`gaps`] of the data pack in the folder, its pictures
/// that are missing included.
///
/// # Errors
///
/// A pack that cannot be read.
pub fn audit(
    data: &std::path::Path,
    hd: &std::path::Path,
) -> anyhow::Result<BTreeMap<String, Gaps>> {
    let pack = ssd_hd::pack::Pack::open(hd)?;
    let mods = ssd_mod::Pack::open(data)?;
    let entries: Vec<_> = mods
        .manifest
        .pose_variant
        .iter()
        .filter(|entry| data.join(&entry.file).is_file())
        .map(|entry| (entry.art.as_str(), entry.when.as_str()))
        .collect();
    Ok(gaps(&entries, pack.art.objects().iter().map(|object| object.id.as_str())))
}

/// The least overlap of a variant's silhouette with its pose's (intersection over union, at the game's pixels).
const MIN_OVERLAP: f32 = 0.5;
/// The least overlap of a close-up with the figure of the plane it is drawn over: higher than a pose's, because the
/// picture is fitted to the figure's box first, which alone makes any compact figure overlap it by more than half.
const MIN_CLOSE_UP_OVERLAP: f32 = 0.7;

/// The intersection over union of two silhouettes of one size.
fn overlap(a: &Mask, b: &Mask) -> f32 {
    let pairs = || a.opaque.iter().zip(&b.opaque);
    let both = pairs().filter(|&(&a, &b)| a && b).count();
    let either = pairs().filter(|&(&a, &b)| a || b).count();
    both as f32 / either.max(1) as f32
}

/// The silhouette, at the game's pixels, of a canvas of `width` x `height` of them with `picture` stretched to
/// `to` art pixels at `at`: a pixel is opaque when at least half of its art pixels are.
fn silhouette(
    picture: &ssd_mod::derive::Rgba,
    (width, height): (usize, usize),
    to: (usize, usize),
    at: (usize, usize),
) -> Mask {
    let opaque_art = |x: usize, y: usize| {
        let (Some(x), Some(y)) = (x.checked_sub(at.0), y.checked_sub(at.1)) else {
            return false;
        };
        if x >= to.0 || y >= to.1 {
            return false;
        }
        let (x, y) = (x * picture.width / to.0, y * picture.height / to.1);
        picture.rgba[(y * picture.width + x) * 4 + 3] >= 128
    };
    let opaque = (0..width * height)
        .map(|n| {
            let (x, y) = (n % width * SCALE, n / width * SCALE);
            let on =
                (0..SCALE * SCALE).filter(|k| opaque_art(x + k % SCALE, y + k / SCALE)).count();
            on * 2 >= SCALE * SCALE
        })
        .collect();
    Mask { width, height, opaque }
}

/// How much of the silhouette of the pose `original` its variant `picture`, of `margin` art pixels, keeps: the two are
/// compared in the pose's box grown by the margin, the body in the same place. `None` for a picture that is not that
/// box at the art's scale.
pub fn pose_overlap(original: &Mask, picture: &ssd_mod::derive::Rgba, margin: u32) -> Option<f32> {
    let grown = original.grown(margin as usize / SCALE);
    let size = (grown.width * SCALE, grown.height * SCALE);
    ((picture.width, picture.height) == size).then(|| {
        let drawn = silhouette(picture, (grown.width, grown.height), size, (0, 0));
        overlap(&grown, &drawn)
    })
}

/// The same for a close-up over the figure of `plane` (a silhouette with at least one pixel), placed as the game
/// places it: the whole picture, as large as it fits the box of the figure, centred (`docs/mods/art.md`,
/// "Close-ups").
pub fn close_up_overlap(plane: &Mask, picture: &ssd_mod::derive::Rgba) -> f32 {
    let on = || (0..plane.opaque.len()).filter(|&n| plane.opaque[n]);
    let left = on().map(|n| n % plane.width).min().unwrap_or(0);
    let top = on().map(|n| n / plane.width).min().unwrap_or(0);
    let width = on().map(|n| n % plane.width).max().unwrap_or(0) + 1 - left;
    let height = on().map(|n| n / plane.width).max().unwrap_or(0) + 1 - top;
    let figure = Mask {
        width,
        height,
        opaque: (0..width * height).map(|n| plane.at(left + n % width, top + n / width)).collect(),
    };
    let (box_w, box_h) = (width * SCALE, height * SCALE);
    let to = if box_w * picture.height <= box_h * picture.width {
        (box_w, (picture.height * box_w / picture.width).max(1))
    } else {
        ((picture.width * box_h / picture.height).max(1), box_h)
    };
    let at = ((box_w - to.0) / 2, (box_h - to.1) / 2);
    overlap(&figure, &silhouette(picture, (width, height), to, at))
}

/// A variant whose silhouette is not its pose's: a drawing of another pose.
#[derive(Debug, Clone, PartialEq)]
pub struct Misfit {
    pub art: String,
    pub when: String,
    pub file: String,
    /// `None` for a close-up with no plane to compare it with, or a picture that is not its pose's size.
    pub overlap: Option<f32>,
}

/// The silhouette of a plane of `hd-art m7dump` (`plane-idx.png`: the colour indexes in grey, 0 empty).
fn plane_mask(bytes: &[u8]) -> anyhow::Result<Mask> {
    let picture = ssd_mod::derive::read_png(bytes)?;
    let opaque: Vec<bool> = picture.rgba.as_chunks::<4>().0.iter().map(|p| p[0] != 0).collect();
    anyhow::ensure!(opaque.contains(&true), "the plane is empty");
    Ok(Mask { width: picture.width, height: picture.height, opaque })
}

/// The silhouettes of the poses of the HD pack, by their name.
fn masks_of(pack: &ssd_hd::pack::Pack) -> BTreeMap<String, Mask> {
    pack.art
        .objects()
        .iter()
        .map(|object| {
            let (width, height) = (usize::from(object.width), usize::from(object.height));
            let opaque =
                (0..width * height).map(|n| object.opaque_at(n % width, n / width)).collect();
            (object.id.clone(), Mask { width, height, opaque })
        })
        .collect()
}

/// The silhouette of the pose `art`, when the HD pack holds one: a newer pack has pictures of poses without it, and
/// nothing can be compared with those.
fn shape<'a>(masks: &'a BTreeMap<String, Mask>, art: &str) -> Option<&'a Mask> {
    masks.get(art).filter(|mask| mask.count() > 0)
}

/// The variants of the data pack in `data` that are drawn in another pose than the one they replace: every variant of
/// a pose of the HD pack against that pose, and, with `planes` (a folder of `u<unit>.png`, each the `plane-idx.png`
/// of that unit's close-up plane), every close-up against the plane's figure.
///
/// # Errors
///
/// A pack, a picture or a plane that cannot be read.
pub fn pose_check(
    data: &std::path::Path,
    hd: &std::path::Path,
    planes: Option<&std::path::Path>,
) -> anyhow::Result<Vec<Misfit>> {
    let masks = masks_of(&ssd_hd::pack::Pack::open(hd)?);
    let mods = ssd_mod::Pack::open(data)?;
    let read = |path: &std::path::Path| {
        std::fs::read(path).with_context(|| format!("cannot read {}", path.display()))
    };
    let mut found = Vec::new();
    for entry in &mods.manifest.pose_variant {
        let path = data.join(&entry.file);
        let planes = planes.filter(|_| entry.art == ssd_hd::CLOSE_UP);
        let pose = shape(&masks, &entry.art);
        if !path.is_file() || planes.is_none() && pose.is_none() {
            continue;
        }
        let picture =
            ssd_mod::derive::read_png(&read(&path)?).with_context(|| path.display().to_string())?;
        let (shared, least) = if let Some(folder) = planes {
            let plane = folder.join(format!("{}.png", entry.when.replace("unit ", "u")));
            let shared = if plane.is_file() {
                let mask =
                    plane_mask(&read(&plane)?).with_context(|| plane.display().to_string())?;
                Some(close_up_overlap(&mask, &picture))
            } else {
                None
            };
            (shared, MIN_CLOSE_UP_OVERLAP)
        } else {
            (pose.and_then(|pose| pose_overlap(pose, &picture, entry.margin)), MIN_OVERLAP)
        };
        if shared.is_none_or(|shared| shared < least) {
            found.push(Misfit {
                art: entry.art.clone(),
                when: entry.when.clone(),
                file: entry.file.clone(),
                overlap: shared,
            });
        }
    }
    Ok(found)
}

/// The file of a variant the command makes, in the art folder.
fn file_of(cut: &Cut) -> String {
    format!("variants/{PREFIX}{}-{}.png", cut.set, cut.art)
}

/// The command line of `mod-pose-cuts`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Args {
    pub art: PathBuf,
    pub pack: PathBuf,
    pub likes: Option<PathBuf>,
}

/// # Errors
///
/// A missing or unknown argument.
pub fn parse_args(args: &[&str]) -> Result<Args, String> {
    let usage = || "takes <art folder> --pack <installed HD pack> [--likes <file>]".to_owned();
    let (mut art, mut pack, mut likes) = (None, None, None);
    let mut rest = args.iter();
    while let Some(&arg) = rest.next() {
        let slot = match arg {
            "--pack" => &mut pack,
            "--likes" => &mut likes,
            _ if arg.starts_with("--") || art.is_some() => return Err(usage()),
            _ => {
                art = Some(PathBuf::from(arg));
                continue;
            }
        };
        let value = rest.next().ok_or_else(usage)?;
        if slot.replace(PathBuf::from(value)).is_some() {
            return Err(usage());
        }
    }
    Ok(Args { art: art.ok_or_else(usage)?, pack: pack.ok_or_else(usage)?, likes })
}

/// Clears the `margin` pixels along each side of `rgba`, a picture `width` pixels wide, that is `cut` (left, right,
/// top, bottom).
fn clear_cut_margins(rgba: &mut [u8], width: usize, margin: usize, cut: [bool; 4]) {
    let height = rgba.len() / 4 / width;
    for (n, pixel) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (n % width, n / width);
        if cut[0] && x < margin
            || cut[1] && x >= width - margin
            || cut[2] && y < margin
            || cut[3] && y >= height - margin
        {
            *pixel = [0; 4];
        }
    }
}

/// The window `(x, y, width, height)` of the PNG `picture`, which must be `full` pixels, as a PNG; transparent where
/// the window is past the picture.
fn window(
    picture: &[u8],
    full: (usize, usize),
    (x, y, width, height): (i32, i32, usize, usize),
    margin: usize,
    cut: [bool; 4],
) -> anyhow::Result<Vec<u8>> {
    let whole = ssd_mod::derive::read_png(picture)?;
    anyhow::ensure!(
        (whole.width, whole.height) == full,
        "it is {} x {}, its pose {} x {}",
        whole.width,
        whole.height,
        full.0,
        full.1
    );
    let mut rows = vec![0_u8; width * height * 4];
    for (n, pixel) in rows.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let column = i64::from(x) + (n % width) as i64;
        let row = i64::from(y) + (n / width) as i64;
        if (0..whole.width as i64).contains(&column) && (0..whole.height as i64).contains(&row) {
            let at = (row as usize * whole.width + column as usize) * 4;
            pixel.copy_from_slice(&whole.rgba[at..at + 4]);
        }
    }
    clear_cut_margins(&mut rows, width, margin, cut);
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, u32::try_from(width)?, u32::try_from(height)?);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(&rows)?;
    Ok(bytes)
}

/// Adds the cut variants to the art folder and returns how many.
///
/// # Errors
///
/// A pack or an index that cannot be read, a picture that is not its pose's size, or a destination that git would
/// track.
pub fn run(args: &Args) -> anyhow::Result<(Vec<Cut>, usize)> {
    let pack = ssd_hd::pack::Pack::open(&args.pack)?;
    let masks = masks_of(&pack);
    let index = args.art.join("variants").join("index.json");
    let text = std::fs::read_to_string(&index)
        .with_context(|| format!("cannot read {}", index.display()))?;
    let mut entries: Vec<Entry> =
        serde_json::from_str(&text).with_context(|| index.display().to_string())?;
    let first = std::path::absolute(args.art.join("variants").join(format!("{PREFIX}x.png")))?;
    if crate::mod_map_art::tracked_by_git(&first)? {
        bail!("{} is in a repository that does not ignore it", first.display());
    }
    let made = |entry: &Entry| entry.file.starts_with(&format!("variants/{PREFIX}"));
    entries.retain(|entry| !made(entry));
    // The named poses last: they may be drawn as a cut one.
    let mut skipped = 0;
    let mut cuts = plan(&entries, &masks);
    if let Some(path) = &args.likes {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("cannot read {}", path.display()))?;
        let list = likes(&text).with_context(|| path.display().to_string())?;
        let list = not_cut(list, &cuts);
        let mut known = entries.clone();
        known.extend(cuts.iter().map(|cut| Entry {
            art: cut.art.clone(),
            file: file_of(cut),
            set: cut.set.clone(),
            when: cut.when.clone(),
            margin: 0,
            other: serde_json::Map::new(),
        }));
        let (named, other) = named(&known, &list).with_context(|| path.display().to_string())?;
        skipped = other;
        for cut in &named {
            anyhow::ensure!(masks.contains_key(&cut.art), "no pose `{}` in the pack", cut.art);
        }
        cuts.extend(named);
    }
    let mut files: BTreeMap<(String, String), Entry> =
        entries.iter().map(|e| ((e.art.clone(), e.when.clone()), e.clone())).collect();
    for cut in &cuts {
        let from = &files[&(cut.whole.clone(), cut.when.clone())];
        let (margin, other) = (from.margin, from.other.clone());
        let source = args.art.join(&from.file);
        let picture =
            std::fs::read(&source).with_context(|| format!("cannot read {}", source.display()))?;
        let (full, part) = (&masks[&cut.whole], &masks[&cut.art]);
        // The whole's box is at (margin, margin) in its picture: the window grown by the margin starts at the
        // window's own corner
        let grown = 2 * margin as usize;
        let cropped = window(
            &picture,
            (full.width * SCALE + grown, full.height * SCALE + grown),
            (
                cut.x * SCALE as i32,
                cut.y * SCALE as i32,
                part.width * SCALE + grown,
                part.height * SCALE + grown,
            ),
            margin as usize,
            cut.cut,
        )
        .with_context(|| source.display().to_string())?;
        let file = file_of(cut);
        std::fs::write(args.art.join(&file), cropped)
            .with_context(|| format!("cannot write {file}"))?;
        let entry = Entry {
            art: cut.art.clone(),
            file,
            set: cut.set.clone(),
            when: cut.when.clone(),
            margin,
            other,
        };
        files.insert((cut.art.clone(), cut.when.clone()), entry.clone());
        entries.push(entry);
    }
    let text = serde_json::to_string_pretty(&entries)?;
    std::fs::write(&index, text + "\n")
        .with_context(|| format!("cannot write {}", index.display()))?;
    Ok((cuts, skipped))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A silhouette from rows of `#` and `.`.
    fn mask(rows: &[&str]) -> Mask {
        let opaque = rows.iter().flat_map(|row| row.bytes().map(|b| b == b'#')).collect();
        Mask { width: rows[0].len(), height: rows.len(), opaque }
    }

    /// A 10 x 10 pose with a notch, so that its windows differ from place to place.
    fn pose() -> Mask {
        let mut found = mask(&["##########"; 10]);
        for (x, y) in [(2, 1), (7, 4), (3, 8)] {
            found.opaque[y * 10 + x] = false;
        }
        found
    }

    fn window(of: &Mask, (x, y): (usize, usize), (width, height): (usize, usize)) -> Mask {
        let opaque = (0..width * height).map(|n| of.at(x + n % width, y + n / width)).collect();
        Mask { width, height, opaque }
    }

    #[test]
    fn a_part_cut_along_one_straight_edge_is_found_with_its_place() {
        let whole = pose();
        let right = window(&whole, (4, 0), (6, 10));
        assert_eq!(find_cut(&right, [("whole", &whole)]), Some(("whole", 4, 0)));
        let top = window(&whole, (0, 0), (10, 6));
        assert_eq!(find_cut(&top, [("whole", &whole)]), Some(("whole", 0, 0)));
        // A window from the middle leaves pixels on two sides: not a cut.
        let middle = window(&whole, (2, 2), (6, 6));
        assert_eq!(find_cut(&middle, [("whole", &whole)]), None);
        // Too small to tell poses apart.
        assert_eq!(find_cut(&window(&whole, (0, 0), (10, 1)), [("whole", &whole)]), None);
    }

    #[test]
    fn of_two_wholes_the_one_the_part_shows_the_most_of_wins() {
        let (large, small) = (pose(), window(&pose(), (0, 0), (10, 8)));
        let part = window(&large, (0, 0), (10, 6));
        let found = find_cut(&part, [("large", &large), ("small", &small)]);
        assert_eq!(found, Some(("small", 0, 0)));
    }

    fn entry(art: &str, set: &str, when: &str) -> Entry {
        Entry {
            art: art.to_owned(),
            file: format!("variants/{art}.png"),
            set: set.to_owned(),
            when: when.to_owned(),
            margin: 0,
            other: serde_json::Map::new(),
        }
    }

    #[test]
    fn a_like_whose_pose_is_a_cut_gives_way_to_the_cut() {
        let like = |pose: &str, when: &str| Like {
            pose: pose.to_owned(),
            of: "battle-a-000".to_owned(),
            when: when.to_owned(),
            at: [0, 0],
        };
        let cut = Cut {
            art: "battle-a-001".to_owned(),
            set: "a".to_owned(),
            when: "unit 1".to_owned(),
            whole: "battle-a-002".to_owned(),
            x: 0,
            y: 0,
            cut: [false; 4],
        };
        let likes = vec![like("battle-a-001", "unit 1"), like("battle-a-001", "unit 2")];
        assert_eq!(not_cut(likes, &[cut]), vec![like("battle-a-001", "unit 2")]);
    }

    #[test]
    fn a_pose_the_pack_holds_no_silhouette_of_is_not_compared() {
        let blank = Mask { width: 10, height: 10, opaque: vec![false; 100] };
        let masks = BTreeMap::from([
            ("battle-a-900".to_owned(), blank),
            ("battle-a-000".to_owned(), pose()),
        ]);
        assert!(shape(&masks, "battle-a-900").is_none());
        assert_eq!(shape(&masks, "battle-a-000"), Some(&pose()));
    }

    #[test]
    fn a_unit_lacks_the_poses_of_its_families_that_have_no_variant_and_a_close_up() {
        let objects = [
            "battle-a-000",
            "battle-a-001",
            "battle-a-002",
            "gallery-a-u1-000",
            "gallery-a-u1-001",
            "gallery-a-u1-002",
            "field-a-000",
        ];
        // Two of the three of `battle-a` are covered; a third of `gallery-a-u1` is too little for it to be the unit's.
        let variants = [
            ("battle-a-000", "unit 105"),
            ("battle-a-002", "unit 105"),
            ("gallery-a-u1-000", "unit 105"),
        ];
        let found = gaps(&variants, objects);
        let unit = &found["unit 105"];
        assert!(unit.no_close_up);
        assert_eq!(unit.poses, ["battle-a-001"]);
        let whole = [
            ("battle-a-000", "unit 105"),
            ("battle-a-001", "always"),
            ("battle-a-002", "unit 105"),
            ("closeup", "unit 105"),
        ];
        assert!(gaps(&whole, objects).is_empty());
    }

    /// A picture, `SCALE` art pixels to a pixel of `of`, opaque where `of` is.
    fn painted(of: &Mask) -> ssd_mod::derive::Rgba {
        let (width, height) = (of.width * SCALE, of.height * SCALE);
        let rgba = (0..width * height)
            .flat_map(|n| {
                [9, 9, 9, if of.at(n % width / SCALE, n / width / SCALE) { 255 } else { 0 }]
            })
            .collect();
        ssd_mod::derive::Rgba { width, height, rgba }
    }

    #[test]
    fn a_picture_in_its_poses_silhouette_overlaps_it_whole_and_another_pose_does_not() {
        // A figure with spread arms, and one curled in a corner of the same box.
        let spread = mask(&["...##...", "########", "...##...", "..#..#.."]);
        let curled = mask(&["#####...", "####....", "###.....", "##......"]);
        let same = pose_overlap(&spread, &painted(&spread), 0).unwrap();
        assert!((same - 1.0).abs() < f32::EPSILON, "{same}");
        let other = pose_overlap(&spread, &painted(&curled), 0).unwrap();
        assert!(other < MIN_OVERLAP, "{other}");
        // A pose variant's picture is its pose's box, four art pixels to a pixel.
        assert!(pose_overlap(&spread, &painted(&window(&spread, (0, 0), (4, 4))), 0).is_none());
        // With a margin the picture is the grown box, the body in the same place.
        let in_place = pose_overlap(&spread, &painted(&spread.grown(2)), 8).unwrap();
        assert!((in_place - 1.0).abs() < f32::EPSILON, "{in_place}");
        assert!(pose_overlap(&spread, &painted(&spread), 8).is_none());
    }

    #[test]
    fn a_close_up_is_compared_as_it_is_drawn_fitted_to_the_figures_box() {
        // The plane: the figure away from the corner. Its picture is any size: here the figure twice as large.
        let figure = mask(&["..####..", "########", "#.####.#", "#..##..#"]);
        let mut plane = mask(&["................"; 12]);
        for y in 0..figure.height {
            for x in 0..figure.width {
                plane.opaque[(y + 5) * plane.width + x + 3] = figure.at(x, y);
            }
        }
        let doubled = Mask {
            width: 16,
            height: 8,
            opaque: (0..128).map(|n| figure.at(n % 16 / 2, n / 16 / 2)).collect(),
        };
        let fitted = close_up_overlap(&plane, &painted(&doubled));
        assert!(fitted > 0.99, "{fitted}");
        // The same figure on its side does not fit the box.
        let turned = Mask {
            width: 4,
            height: 8,
            opaque: (0..32).map(|n| figure.at(n / 4, n % 4)).collect(),
        };
        assert!(close_up_overlap(&plane, &painted(&turned)) < MIN_CLOSE_UP_OVERLAP);
    }

    #[test]
    fn a_family_is_a_name_without_its_number_and_its_gallery_unit() {
        assert_eq!(family("battle-vegeta-007"), "battle-vegeta");
        assert_eq!(family("gallery-enemy-frieza-u54-005"), "gallery-enemy-frieza");
        assert_eq!(family("gallery-enemy-frieza-u100-029"), "gallery-enemy-frieza");
        assert_eq!(family("gallery-party-goku-ssj-003"), "gallery-party-goku-ssj");
        assert_eq!(family("noartfix-3e980b7260"), "noartfix-3e980b7260");
    }

    #[test]
    fn a_set_takes_the_cut_poses_of_its_families_and_the_unit_sets_the_unnamed_pieces() {
        let whole = pose();
        let part = window(&whole, (4, 0), (6, 10));
        let names = ["battle-a-000", "battle-a-001", "battle-b-001", "noartfix-12", "field-a-001"];
        let mut masks: BTreeMap<String, Mask> =
            names.iter().map(|&n| (n.to_owned(), part.clone())).collect();
        masks.insert("battle-a-000".to_owned(), whole);
        let one = plan(&[entry("battle-a-000", "unit-set", "unit 105")], &masks);
        let arts: Vec<&str> = one.iter().map(|c| c.art.as_str()).collect();
        assert_eq!(arts, ["battle-a-001", "noartfix-12"], "not another family, nor the field");
        assert_eq!((one[0].whole.as_str(), one[0].x, one[0].y), ("battle-a-000", 4, 0));
        let always = plan(&[entry("battle-a-000", "all", "always")], &masks);
        assert_eq!(always.len(), 1, "a set drawn on every unit takes no unnamed piece");
    }

    #[test]
    fn a_named_like_takes_the_other_poses_set_and_place() {
        let entries = [entry("battle-a-000", "unit-set", "unit 105")];
        let text = "[[like]]
pose = \"battle-a-007\"
of = \"battle-a-000\"
                    when = \"unit 105\"
at = [-3, 2]
";
        let (made, skipped) = named(&entries, &likes(text).unwrap()).unwrap();
        assert_eq!(skipped, 0);
        let wanted = Cut {
            art: "battle-a-007".to_owned(),
            set: "unit-set".to_owned(),
            when: "unit 105".to_owned(),
            whole: "battle-a-000".to_owned(),
            x: -3,
            y: 2,
            cut: [false; 4],
        };
        assert_eq!(made, [wanted]);
        // A pose with a variant of its own, and a whole without one, are mistakes of the list.
        let own = text.replace("battle-a-007", "battle-a-000");
        assert!(named(&entries, &likes(&own).unwrap()).is_err());
        let bare = text.replace("of = \"battle-a-000", "of = \"battle-a-001");
        assert!(named(&entries, &likes(&bare).unwrap()).is_err());
        // A like for a unit the folder has no set of is skipped and counted: the likes of a chapter serve a folder that
        // holds one of its sets.
        let other = text.replace("unit 105", "unit 106");
        let (made, skipped) = named(&entries, &likes(&other).unwrap()).unwrap();
        assert_eq!((made.len(), skipped), (0, 1));
    }

    #[test]
    fn a_window_past_the_picture_is_transparent_there() {
        // A 2 x 2 picture, and a 2 x 2 window one pixel to its left.
        let mut source = Vec::new();
        let mut encoder = png::Encoder::new(&mut source, 2, 2);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header().unwrap().write_image_data(&[7; 16]).unwrap();
        let cut = super::window(&source, (2, 2), (-1, 0, 2, 2), 0, [false; 4]).unwrap();
        let found = ssd_mod::derive::read_png(&cut).unwrap();
        assert_eq!(found.rgba, [0, 0, 0, 0, 7, 7, 7, 7, 0, 0, 0, 0, 7, 7, 7, 7]);
    }

    #[test]
    fn a_cut_variant_keeps_the_margin_except_along_the_cut() {
        let whole = pose();
        let part = window(&whole, (4, 0), (6, 10));
        let masks =
            BTreeMap::from([("battle-a-000".to_owned(), whole), ("battle-a-001".to_owned(), part)]);
        let cuts = plan(&[entry("battle-a-000", "set", "unit 105")], &masks);
        assert_eq!(cuts[0].cut, [true, false, false, false], "cut on the left alone");
        // An opaque 3 x 3 picture, its margin of one pixel cleared on the left: the corners there too.
        let mut rgba = vec![7_u8; 3 * 3 * 4];
        clear_cut_margins(&mut rgba, 3, 1, cuts[0].cut);
        let alpha: Vec<u8> = rgba.as_chunks::<4>().0.iter().map(|p| p[3]).collect();
        assert_eq!(alpha, [0, 7, 7, 0, 7, 7, 0, 7, 7]);
    }

    #[test]
    fn an_entry_keeps_its_margin_and_its_other_fields() {
        let text =
            r#"{"art":"a","file":"f","set":"s","when":"always","margin":8,"chapters":["c"]}"#;
        let read: Entry = serde_json::from_str(text).unwrap();
        assert_eq!(read.margin, 8);
        let written = serde_json::to_value(&read).unwrap();
        assert_eq!(written, serde_json::from_str::<serde_json::Value>(text).unwrap());
        let plain = serde_json::to_string(&entry("a", "s", "always")).unwrap();
        assert!(!plain.contains("margin"), "{plain}");
    }

    #[test]
    fn of_two_sets_with_one_condition_a_family_belongs_to_the_one_that_covers_more_of_it() {
        let whole = pose();
        let part = window(&whole, (4, 0), (6, 10));
        let mut masks = BTreeMap::new();
        for name in ["battle-a-000", "battle-a-001", "battle-a-002"] {
            masks.insert(name.to_owned(), whole.clone());
        }
        masks.insert("battle-a-009".to_owned(), part);
        let entries = [
            entry("battle-a-000", "first", "always"),
            entry("battle-a-001", "second", "always"),
            entry("battle-a-002", "second", "always"),
        ];
        let cuts = plan(&entries, &masks);
        assert_eq!(cuts.len(), 1);
        assert_eq!((cuts[0].art.as_str(), cuts[0].set.as_str()), ("battle-a-009", "second"));
    }
}
