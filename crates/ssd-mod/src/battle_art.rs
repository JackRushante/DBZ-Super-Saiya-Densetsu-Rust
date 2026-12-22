//! Battle backgrounds of a pack (`[[battle_background]]`, `docs/mods/art.md`, "Battle backgrounds"), on the battles of
//! the entry's pack maps. A picture, which the Enhanced renderer draws in place of the HD art of one background layer, or
//! `hide`, which draws nothing for a near layer: the game's own picture, and so the Classic one, does not change with
//! those. `like`, the original map whose background the maps take: the game's own, in Classic and Enhanced.

use crate::{BattleBackgroundEntry, Pack, PackError, derive, overlaps};

/// The pictures' sizes by the start of the layer's name: a far layer of a battle (512 x 512 game pixels), its near layer
/// (512 x 256) and the picture of the command screen (256 x 176), at 4x.
const SIZES: [(&str, (usize, usize)); 3] =
    [("far-", (2048, 2048)), ("near-", (2048, 1024)), ("cmd-", (1024, 704))];

/// The original's maps a `like` names.
const ORIGINAL_MAPS: u8 = 48;

/// What an entry is: one of the three forms, or none.
enum Form<'a> {
    Picture(&'a str, &'a str),
    Hide(&'a str),
    Like(u8),
}

fn form(entry: &BattleBackgroundEntry) -> Option<Form<'_>> {
    match (entry.file.as_deref(), entry.replaces.as_deref(), entry.hide, entry.like) {
        (Some(file), Some(layer), false, None) => Some(Form::Picture(file, layer)),
        (None, Some(layer), true, None) => Some(Form::Hide(layer)),
        (None, None, false, Some(like)) => Some(Form::Like(like)),
        _ => None,
    }
}

/// The refusals of the battle backgrounds of a set: each is of one form and names maps of its own pack; a picture is of a
/// known kind of layer and in the pack at the layer's size; only a near layer is hidden; a `like` is a map of the
/// original; and a map's layer, and its `like`, are given once in a session.
pub(crate) fn check(packs: &[Pack]) -> Vec<PackError> {
    let mut errors = Vec::new();
    // (layer, `None` for the `like`, map) given so far, each with the scope of its entry
    let mut given: Vec<(Option<&str>, u8, &[String])> = Vec::new();
    for pack in packs {
        let id = pack.manifest.pack.id.as_str();
        for entry in &pack.manifest.battle_background {
            let name = entry.file.as_deref().or(entry.replaces.as_deref()).unwrap_or("like");
            let refused = |detail: String| PackError::Art {
                pack: id.to_owned(),
                file: name.to_owned(),
                detail,
            };
            if entry.maps.is_empty() {
                errors.push(refused("a [[battle_background]] names no map".to_owned()));
            }
            let layer = entry.replaces.as_deref();
            for &map in &entry.maps {
                if !pack.manifest.map.iter().any(|own| own.id == map) {
                    errors.push(refused(format!("map {map} is no [[map]] of the pack")));
                }
                let twice = given.iter().any(|&(other_layer, other, scope)| {
                    other_layer == layer && other == map && overlaps(scope, &entry.chapters)
                });
                if twice {
                    let what = layer.map_or("`like`".to_owned(), |l| format!("the layer `{l}`"));
                    errors.push(refused(format!("{what} of map {map} is given twice")));
                }
                given.push((layer, map, &entry.chapters));
            }
            let (file, layer) = match form(entry) {
                None => {
                    errors.push(refused(
                        "a [[battle_background]] is one of: `file` and `replaces`; `replaces` and \
                         `hide`; `like`"
                            .to_owned(),
                    ));
                    continue;
                }
                Some(Form::Like(like)) => {
                    if like >= ORIGINAL_MAPS {
                        errors.push(refused(format!("`like` is a map from 0 to 47, not {like}")));
                    }
                    continue;
                }
                Some(Form::Hide(layer)) => {
                    if !layer.starts_with("near-") {
                        errors.push(refused(format!(
                            "`{layer}` cannot be hidden: only a `near-` layer has another under it"
                        )));
                    }
                    continue;
                }
                Some(Form::Picture(file, layer)) => (file, layer),
            };
            let Some(&(_, size)) = SIZES.iter().find(|(start, _)| layer.starts_with(start)) else {
                errors.push(refused(format!(
                    "`{layer}` is no layer a pack replaces: a `far-`, `near-` or `cmd-` background of the HD art"
                )));
                continue;
            };
            let Some(head) = pack.picture_head(file) else {
                errors.push(PackError::MissingFile { pack: id.to_owned(), file: file.to_owned() });
                continue;
            };
            match derive::picture_size(head) {
                Ok(found) if found == size => {}
                Ok((width, height)) => errors.push(refused(format!(
                    "the picture is {width} x {height} pixels: `{layer}` is {} x {}",
                    size.0, size.1
                ))),
                Err(error) => errors.push(refused(error.to_string())),
            }
        }
    }
    errors
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{flat, pack, png, rom};
    use crate::{MapEntry, build};

    fn with_background(maps: Vec<u8>, replaces: &str, width: u32, height: u32) -> Pack {
        let mut art = pack("art.pack", "1.0.0", &[]);
        art.manifest.map.push(MapEntry {
            id: 66,
            file: "maps/a.tmj".to_owned(),
            chapters: Vec::new(),
        });
        art.manifest.battle_background.push(BattleBackgroundEntry {
            file: Some("battle/city.png".to_owned()),
            replaces: Some(replaces.to_owned()),
            maps,
            chapters: Vec::new(),
            hide: false,
            like: None,
        });
        let picture = png(width, height, &flat(width, height, [9, 9, 9]));
        art.files.insert("battle/city.png".to_owned(), picture);
        art
    }

    fn refusals(pack: Pack) -> String {
        check(&[pack]).iter().map(ToString::to_string).collect::<Vec<_>>().join("\n")
    }

    #[test]
    fn a_battle_background_needs_a_map_of_its_pack_a_known_layer_and_the_layers_size() {
        assert_eq!(refusals(with_background(vec![66], "cmd-earth-bay", 1024, 704)), "");
        assert!(refusals(with_background(vec![67], "cmd-earth-bay", 1024, 704)).contains("map 67"));
        assert!(refusals(with_background(vec![], "cmd-earth-bay", 1024, 704)).contains("no map"));
        assert!(refusals(with_background(vec![66], "earth", 1024, 704)).contains("no layer"));
        assert!(
            refusals(with_background(vec![66], "far-earth-plain", 1024, 704))
                .contains("2048 x 2048")
        );
        let mut twice = with_background(vec![66], "cmd-earth-bay", 1024, 704);
        twice.manifest.battle_background.push(twice.manifest.battle_background[0].clone());
        assert!(refusals(twice).contains("given twice"));
    }

    #[test]
    fn the_image_lists_the_battle_backgrounds_of_the_session() {
        let mut one = with_background(vec![66], "cmd-earth-bay", 1024, 704);
        one.manifest.battle_background[0].chapters = vec!["c1".to_owned()];
        let packs = [one];
        assert_eq!(build(&rom(), &packs, None).unwrap().battle_art, []);
        let built = build(&rom(), &packs, Some("c1")).unwrap().battle_art;
        assert_eq!(built.len(), 1);
        assert_eq!(
            (built[0].replaces.as_str(), built[0].maps.as_slice()),
            ("cmd-earth-bay", &[66][..])
        );
        // A session without map 66 has no background for it.
        let mut elsewhere = packs[0].clone();
        elsewhere.manifest.map[0].chapters = vec!["c2".to_owned()];
        assert_eq!(build(&rom(), &[elsewhere], Some("c1")).unwrap().battle_art, []);
    }

    /// A pack with map 66 and one entry that has no picture: a hidden layer, or an original map's background.
    fn without_picture(replaces: Option<&str>, hide: bool, like: Option<u8>) -> Pack {
        let mut art = with_background(vec![66], "far-earth-plain", 8, 8);
        art.files.clear();
        let entry = &mut art.manifest.battle_background[0];
        entry.file = None;
        entry.replaces = replaces.map(str::to_owned);
        entry.hide = hide;
        entry.like = like;
        art
    }

    #[test]
    fn a_near_layer_is_hidden_or_has_a_picture_of_its_own_size() {
        assert_eq!(refusals(with_background(vec![66], "near-namek-grass", 2048, 1024)), "");
        assert!(
            refusals(with_background(vec![66], "near-namek-grass", 2048, 2048))
                .contains("2048 x 1024")
        );
        assert_eq!(refusals(without_picture(Some("near-namek-grass"), true, None)), "");
        // Only a near layer has something under it
        assert!(
            refusals(without_picture(Some("far-earth-plain"), true, None))
                .contains("only a `near-`")
        );
        assert!(
            refusals(without_picture(Some("near-namek-grass"), false, None)).contains("one of")
        );
        let mut both = with_background(vec![66], "near-namek-grass", 2048, 1024);
        both.manifest.battle_background[0].hide = true;
        assert!(refusals(both).contains("one of"));
    }

    #[test]
    fn a_map_takes_the_background_of_one_original_map() {
        assert_eq!(refusals(without_picture(None, false, Some(7))), "");
        assert!(refusals(without_picture(None, false, Some(48))).contains("0 to 47"));
        assert!(refusals(without_picture(None, false, None)).contains("one of"));
        assert!(
            refusals(without_picture(Some("far-earth-plain"), false, Some(7))).contains("one of")
        );
        let mut twice = without_picture(None, false, Some(7));
        let mut second = twice.manifest.battle_background[0].clone();
        second.like = Some(1);
        twice.manifest.battle_background.push(second);
        assert!(refusals(twice).contains("given twice"));
    }

    /// A map of one block, with `palette_like` 34.
    const ONE_BLOCK: &str = r#"{ "width": 1, "height": 1, "tilewidth": 256, "tileheight": 256,
  "properties": [ { "name": "music_like", "type": "int", "value": 34 }, { "name": "palette_like", "type": "int", "value": 34 } ],
  "tilesets": [ { "firstgid": 1, "name": "blocks", "tilecount": 120 } ],
  "layers": [ { "type": "tilelayer", "name": "blocks", "width": 1, "height": 1, "data": [1] },
    { "type": "objectgroup", "name": "objects", "objects": [] },
    { "type": "objectgroup", "name": "zones", "objects": [] },
    { "type": "objectgroup", "name": "start", "objects": [ { "name": "start", "x": 8, "y": 8 } ] } ] }"#;

    #[test]
    fn a_maps_header_ends_with_the_map_its_battle_background_is_like() {
        let mut one = with_background(vec![66], "cmd-earth-bay", 1024, 704);
        one.files.insert("maps/a.tmj".to_owned(), ONE_BLOCK.as_bytes().to_vec());
        let battle_like = |pack: &Pack, chapter: Option<&str>| {
            let built = build(&rom(), std::slice::from_ref(pack), chapter).unwrap();
            let slot = built
                .placements
                .iter()
                .find(|p| p.family == crate::Family::MapHeader && p.id == 66)
                .expect("the map's header");
            assert_eq!(slot.len, 10);
            let header = &built.bytes[crate::image::file_offset(slot.address)..][..10];
            (header[3], header[9], built.battle_art.len())
        };
        // Without a `like`, the map's `palette_like`
        assert_eq!(battle_like(&one, None), (34, 34, 1));
        let mut like = one.manifest.battle_background[0].clone();
        (like.file, like.replaces, like.like) = (None, None, Some(7));
        like.chapters = vec!["c1".to_owned()];
        one.manifest.battle_background.push(like);
        assert_eq!(battle_like(&one, None), (34, 34, 1));
        // The entry is no picture of the HD art
        assert_eq!(battle_like(&one, Some("c1")), (34, 7, 1));
    }

    /// Every map of the story pack says what it fights before, so that none is on the meadow of its `palette_like` by
    /// accident: a `like` (an original map's background) or its own far picture, which hides the meadow's near layer.
    #[test]
    #[cfg_attr(
        not(story_drawings),
        ignore = "needs the story pack's drawings (see CONTRIBUTING.md)"
    )]
    fn every_map_of_the_story_pack_names_its_battle_background() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/story-trunks");
        let pack = Pack::open(std::path::Path::new(dir)).unwrap();
        let entries = &pack.manifest.battle_background;
        for chapter in ["trunks", "androids", "cell"] {
            for map in
                pack.manifest.map.iter().filter(|m| crate::applies(&m.chapters, Some(chapter)))
            {
                let own: Vec<_> = entries
                    .iter()
                    .filter(|e| {
                        e.maps.contains(&map.id) && crate::applies(&e.chapters, Some(chapter))
                    })
                    .collect();
                let has = |layer: &str| own.iter().any(|e| e.replaces.as_deref() == Some(layer));
                let like = own.iter().any(|e| e.like.is_some());
                let far = has("far-earth-plain");
                assert!(like != far, "map {}: a `like` or a far picture, one of the two", map.id);
                if far {
                    assert!(has("cmd-earth-bay") && has("cmd-earth-shore"), "map {}: cmd", map.id);
                    assert!(has("near-namek-grass"), "map {}: the meadow's near layer", map.id);
                }
            }
        }
    }

    #[test]
    #[cfg_attr(
        not(story_drawings),
        ignore = "needs the story pack's drawings (see CONTRIBUTING.md)"
    )]
    fn the_fused_piccolo_has_a_face_of_his_own_in_the_androids() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/story-trunks");
        let pack = Pack::open(std::path::Path::new(dir)).unwrap();
        let face = |id: u8| {
            pack.manifest
                .face
                .iter()
                .find(|f| f.id == id && crate::applies(&f.chapters, Some("androids")))
        };
        // Without one, a battle shows the face of the unit he borrows his sprite from (another character).
        let fused = face(121).expect("unit 121, Piccolo joined with Kami");
        assert_eq!(Some(&fused.hd), face(167).map(|f| &f.hd), "the face of his lines");
    }

    #[test]
    fn the_saiyans_of_the_androids_have_their_transformations() {
        const SUPER_SAIYAN: i64 = 75;
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../examples/story-trunks/androids-tables.toml"
        );
        let tables: toml::Value = toml::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let commands = |unit: i64| -> Vec<i64> {
            tables["unit"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|u| u["id"].as_integer() == Some(unit))
                .filter_map(|u| u.get("command").and_then(toml::Value::as_array))
                .flatten()
                .filter_map(|c| c["id"].as_integer())
                .collect()
        };
        assert_eq!(commands(0), [SUPER_SAIYAN], "Goku, and no Kaioken in the chapters");
        assert_eq!(commands(57), [SUPER_SAIYAN], "Goku who learned the Kaioken has it in his list");
        assert_eq!(commands(80), [SUPER_SAIYAN], "Vegeta");
        for transformed in [59, 75] {
            assert!(
                !commands(transformed).contains(&SUPER_SAIYAN),
                "unit {transformed} is one already"
            );
        }
    }

    #[test]
    fn vegeta_speaks_with_the_super_saiyans_face_from_his_arrival_to_the_end_of_the_fight() {
        let path =
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/story-trunks/text/androids.toml");
        let text = std::fs::read_to_string(path).unwrap();
        for id in [503, 505, 508, 510, 512, 515, 581, 584] {
            let entry =
                text.split("[[").find(|e| e.lines().any(|l| l.trim() == format!("id = {id}")));
            let entry = entry.unwrap_or_else(|| panic!("message {id}"));
            assert!(entry.lines().any(|l| l.trim() == "portrait = 162"), "message {id}: {entry}");
        }
    }
}
