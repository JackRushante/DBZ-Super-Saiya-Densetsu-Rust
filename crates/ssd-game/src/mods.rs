//! The redirectors of the data packs (M10): the wrappers that give the game's readers the pack's
//! data for a slot, read from the directory of the image the machine runs (`ssd_mod::find`).
//!
//! A wrapper follows the cheats' pattern ([`crate::cheats`]): it runs at an instruction the game reaches
//! and either declines, with nothing written and `resume_at` its own key, or replaces the pointer the game
//! just loaded and then does the same. Declining is always the case when there is no pack, so a run
//! without packs is the original's. The wrappers cost nothing of their own (`cycles: Some(0)`), as the
//! cheats' do. Their keys are the stops of the recompiler too ([`entry_points`]).
//!
//! The families: the scripts ([`families`], `03:ACCA`), the face portraits (`01:CA0B`), the message lists
//! (`01:D3D5`) and the strings of the dialogue and the narration (`01:CF63`), and the extension commands of the
//! scene language, which the dispatcher of `03:AC41` runs ([`scene_ext`]). The data
//! of a slot is `ssd_mod::find`'s address; the directory lives in the image, so nothing is installed
//! per pack and [`install`] takes no argument.
//!
//! Two more hooks serve the pack's triggers and objects: the per-frame trigger dispatch, which starts a pack's scene
//! ([`triggers`], `03:F163`), and the talk to an object of a pack map, which speaks the pack's message ([`talk`], `03:9AFC`).
//! The data tables (unit rows, names and command lists, attacks, groups, level rows and caps, and the other reads of a unit's
//! class, defence factor and EXP) are the redirectors of [`tables`]. What a chapter's cast changes of a character slot
//! beside them is [`cast`]'s. The new objects (names, attributes, prices, effects and pictures) are those of [`objects`];
//! their help is a string ([`families`]).

mod androids;
mod battle_money;
mod boxes;
mod bp_copies;
mod bp_damage;
mod bp_kaioken;
mod bp_roster;
mod cast;
mod cell;
pub mod chapter;
mod choices;
pub(crate) use choices::field_cards_on;
pub use choices::{BattleChoices, battle_choices_event};
mod contact;
mod doors;
mod drops;
mod fallen;
mod families;
mod features;
mod field_set;
mod forms;
mod gravity;
pub use gravity::selected as selected_gravity;
mod heart_virus;
mod interludes;
mod kept_power;
mod ladder;
mod level_sheet;
mod levels;
mod limits;
mod maps;
mod moves;
pub mod music;
pub(crate) mod objects;
mod order;
mod party_boosts;
mod progression;
mod quick_win;
mod redirect;
mod scaling;
mod scene_ext;
mod shops;
mod smart_auto;
mod unit_form;
mod walker;
pub use shops::{
    BLOCK_AT as SHOP_BLOCK, PackShop, open_shop, own_line, pack_shops, with_shop_lines,
};
pub mod state;
mod stills;
mod story_battle;
mod super_saiyan;
mod tables;
mod talk;
mod triggers;
mod wide_numbers;
mod wrap;

pub use kept_power::{KeptPower, kept_powers};
pub use limits::{ScouterReading, ScouterWatch, scouter_reading};
pub use progression::{chapter_levels_in, level_cap_in};
use ssd_oracle::{HookAction, HookEntry, HookMode, HookTable, ReturnKind};

/// The hook entries of the redirectors, in Rust mode (`mod_script`, `mod_face`, `mod_message`, `mod_string`,
/// `mod_scene_ext`).
#[must_use]
pub fn hook_entries() -> Vec<HookEntry> {
    let entry = |name: &str, key: u32, func: ssd_oracle::RoutineFn| HookEntry {
        name: name.to_owned(),
        key,
        // A redirector must act on every call: a patch never falls back to the original for timing.
        mode: HookMode::Patch,
        action: HookAction::Routine { func, ret: ReturnKind::Rtl },
        entry_m8: None,
        entry_x8: None,
        flags_mask: 0,
        verify_sample: 1,
        // A wrapper's own cost is zero, as the cheats' (see the module documentation).
        cycles: Some(0),
        bound: None,
        budget_frames: None,
    };
    let mut entries = vec![
        entry("mod_script", families::SCRIPT_KEY, families::script_wrapper),
        entry("mod_face", families::FACE_KEY, families::face_wrapper),
        entry("mod_message", families::MESSAGE_KEY, families::message_wrapper),
        entry("mod_string", families::STRING_KEY, families::string_wrapper),
        // The dispatcher is entered with the accumulator 8-bit (see `scene_ext`): the hook runs only there.
        HookEntry {
            entry_m8: Some(true),
            ..entry("mod_scene_ext", scene_ext::DISPATCH_KEY, scene_ext::scene_ext_wrapper)
        },
        // The pack maps (`maps`): the header, the block words, the objects, the zones and their group, the palettes,
        // the start, the trigger dispatch and the entrances. Each declines for an original map.
        entry("mod_map_header", maps::HEADER_KEY, maps::header_wrapper),
        entry("mod_map_block", maps::BLOCK_KEY, maps::block_wrapper),
        entry("mod_map_objects", maps::OBJECTS_KEY, maps::objects_wrapper),
        entry("mod_map_zone", maps::ZONE_KEY, maps::zone_wrapper),
        entry("mod_map_reset", maps::RESET_KEY, maps::reset_wrapper),
        entry("mod_map_group", maps::GROUP_KEY, maps::group_wrapper),
        entry("mod_map_palette_879a", maps::PALETTE_KEYS[0], maps::palette_879a),
        entry("mod_map_palette_87c6", maps::PALETTE_KEYS[1], maps::palette_87c6),
        entry("mod_map_palette_8e01", maps::PALETTE_KEYS[2], maps::palette_8e01),
        entry("mod_map_palette_86db", maps::PALETTE_KEYS[3], maps::palette_86db),
        entry("mod_map_sprite_sets", maps::SPRITE_SETS_KEY, maps::sprite_sets_wrapper),
        entry("mod_map_start_x", maps::START_X_KEY, maps::start_x_wrapper),
        entry("mod_map_start_y", maps::START_Y_KEY, maps::start_y_wrapper),
        entry("mod_map_trigger", maps::TRIGGER_KEY, maps::trigger_wrapper),
        entry("mod_map_entrance", maps::ENTRANCE_KEY, maps::entrance_wrapper),
        entry("mod_map_list", maps::LIST_KEY, maps::list_wrapper),
        entry(
            "mod_map_background",
            maps::BACKGROUND_KEYS[0],
            maps::background_wrapper::<0x06_EB82>,
        ),
        entry(
            "mod_map_background_colours",
            maps::BACKGROUND_KEYS[1],
            maps::background_wrapper::<0x06_EB04>,
        ),
        entry(
            "mod_map_background_own",
            maps::BACKGROUND_KEYS[2],
            maps::background_wrapper::<0x06_EB34>,
        ),
        entry("mod_map_place_98d1", maps::PLACE_KEYS[0], maps::place_wrapper::<0x05_98D1>),
        entry("mod_map_place_98e1", maps::PLACE_KEYS[1], maps::place_wrapper::<0x05_98E1>),
        entry("mod_map_place_992a", maps::PLACE_KEYS[2], maps::place_wrapper::<0x05_992A>),
        entry("mod_map_place_map", maps::PLACE_MAP_KEY, maps::place_map_wrapper),
        // The per-frame trigger dispatch (`triggers`), before the original's gates: it starts a pack's scene when one holds.
        // Its budget holds the decompression of a walking figure's tiles (`walker::follow`), several frames long.
        HookEntry {
            budget_frames: Some(30),
            ..entry("mod_trigger_dispatch", triggers::DISPATCH_KEY, triggers::dispatch_wrapper)
        },
        // The talk to a map object (`talk`), after the object's own action: a pack map's object speaks its pack message.
        entry("mod_object_talk", talk::TALK_KEY, talk::talk_wrapper),
        // The touch of a map object (`contact`): the people of a pack map start no scene of the original.
        entry("mod_object_touch", contact::CONTACT_KEY, contact::contact_wrapper),
    ];
    // A battle of chosen fighters (`scene_ext`): the party comes back at the battle's end, and the boot forgets one
    // a reset left open. Both do nothing without such a battle.
    entries.push(HookEntry {
        entry_m8: Some(true),
        ..entry("mod_battle_end", scene_ext::BATTLE_END_KEY, scene_ext::battle_end_wrapper)
    });
    entries.push(entry("mod_boot", scene_ext::BOOT_KEY, scene_ext::boot_wrapper));
    // A `join` in a pack's scene: the party list holds the new member.
    entries.push(HookEntry {
        entry_m8: Some(true),
        ..entry("mod_scene_join", scene_ext::JOIN_KEY, scene_ext::join_wrapper)
    });
    // The story battles of a pack's scene (`story_battle`): the ends of a round and of an attack, for the objectives,
    // and the result at the end of the battle. Each does nothing without such a battle.
    for (name, key, func) in [
        (
            "mod_story_round",
            story_battle::ROUND_KEY,
            story_battle::round_wrapper as ssd_oracle::RoutineFn,
        ),
        ("mod_story_attack", story_battle::ATTACK_KEY, story_battle::attack_wrapper),
        ("mod_story_result", story_battle::DECIDE_KEY, story_battle::decide_wrapper),
        // A scene played inside the story battle holds the battle's machine (`interludes`).
        ("mod_interlude", interludes::DISPATCH_KEY, interludes::dispatch_wrapper),
    ] {
        entries.push(HookEntry { entry_m8: Some(true), ..entry(name, key, func) });
    }
    // A battle in a pack's scene: its tables of scene routines end at the original's scenes.
    for (name, key, func) in [
        (
            "mod_scene_battle_start",
            scene_ext::SCENE_START_KEY,
            scene_ext::scene_start_wrapper as ssd_oracle::RoutineFn,
        ),
        (
            "mod_scene_battle_message",
            scene_ext::SCENE_MESSAGE_KEY,
            scene_ext::scene_message_wrapper,
        ),
    ] {
        entries.push(HookEntry { entry_m8: Some(true), ..entry(name, key, func) });
    }
    // The data tables of the packs (`tables`): the unit rows, names and command lists, the attacks, the groups and the levels.
    entries.extend(tables::hook_entries());
    // A chapter's cast (`cast`): the name, the unit, the stats and the level-up of a character slot, and its face.
    entries.extend(cast::hook_entries());
    // The new objects of the packs (`objects`): name, attributes, price, effect and picture.
    entries.extend(objects::hook_entries());
    // The wide BP of the battle and the boost (`state`): the damage, the snapshot and copies, the Kaioken boost.
    entries.extend(bp_damage::hook_entries());
    entries.extend(bp_copies::hook_entries());
    entries.extend(bp_roster::hook_entries());
    entries.extend(bp_kaioken::hook_entries());
    // The chapter wrappers (`chapter`): the two endings, which mark the game completed, and the title, which a chapter's
    // session goes past.
    entries.extend(chapter::hook_entries());
    // The named features of the packs (`features`): each declines when its slot is not in the image.
    entries.extend(features::hook_entries());
    // The androids' battle rules (`androids`): units that absorb ki, units with endless ki.
    entries.extend(androids::hook_entries());
    // The rules of a pack's attacks (drain, stun); units that regenerate act from other modules' hooks.
    entries.extend(cell::hook_entries());
    // The forms of the packs (`forms`): a form's accuracy. It declines without the table.
    entries.extend(forms::hook_entries());
    entries.extend(moves::hook_entries());
    entries.extend(order::hook_entries());
    entries.extend(smart_auto::hook_entries());
    // Battle drops and the weighted object (`drops`): each declines for a run without a pack unit's drop or weighted object.
    entries.extend(drops::hook_entries());
    // The player's quick win over weak enemies (`quick_win`): its hooks decline while the option is off.
    entries.extend(quick_win::hooks());
    // The wide levels and BP on the battle screens (`wide_numbers`): each writes only a number the original cannot show.
    entries.extend(wide_numbers::hook_entries());
    // The 16-bit HP and KI and the wide BP kept from wrapping and truncation (`limits`): each acts only past the widths.
    entries.extend(limits::hook_entries());
    // The field sets of the pack maps (`field_set`): new tiles, colours and collision. Each declines for a map without a set.
    entries.extend(field_set::hook_entries());
    // The shops of the pack maps (`shops`): the stock and the sell list of the original's shop. Each declines for a place that
    // is not a pack shop.
    entries.extend(shops::hook_entries());
    // The gravity capsule (`gravity`): the selector of a trial. It declines outside a trial's selecting phase.
    entries.push(HookEntry {
        entry_m8: Some(true),
        ..entry("mod_gravity_select", gravity::SELECT_KEY, gravity::select_wrapper)
    });
    // A pack scene's `fade` on the field (`scene_ext`): without the original's copy over the sprite tiles.
    entries.push(HookEntry {
        entry_m8: Some(true),
        ..entry("mod_scene_fade", scene_ext::FADE_UPLOAD_KEY, scene_ext::fade_upload_wrapper)
    });
    // Themed music (`music`): the sender of the sound commands. Without cues in the image it does nothing.
    entries.push(entry("mod_music", music::SEND_KEY, music::send_wrapper));
    // The title's own songs, which give way to the track of the theme `title`.
    entries.push(entry("mod_music_title", music::TITLE_SONG_KEYS[0], |ctx| {
        music::title_song_wrapper(ctx, music::TITLE_SONG_KEYS[0]);
    }));
    entries.push(entry("mod_music_title_demo", music::TITLE_SONG_KEYS[1], |ctx| {
        music::title_song_wrapper(ctx, music::TITLE_SONG_KEYS[1]);
    }));
    // The camera of a map load, kept in the map (`maps`).
    entries.push(entry("mod_map_camera", maps::CAMERA_KEY, maps::camera_wrapper));
    entries
}

/// The addresses of the redirectors. The recompiler must stop at each of them, as it does at the
/// cheats' (`xtask recompile`): generated code calls its callees directly, so a redirector it ran
/// inline would never see the game's reader.
#[must_use]
pub fn entry_points() -> Vec<u32> {
    hook_entries().into_iter().map(|entry| entry.key).collect()
}

/// Installs the redirectors into `table`, replacing the entries at their addresses. Only the
/// Enhanced mode gets them: Classic never installs them.
pub fn install(table: &mut HookTable) {
    for entry in hook_entries() {
        table.insert(entry);
    }
}

/// The enemy of `slot` (0 to 4) of the battle in progress becomes `unit`, at full HP and KI (the scene command `battle.form`,
/// `docs/mods/scenes.md`): for a routine that runs while a battle waits (a scene inside a battle, a test's hook). Whether it
/// changed: an empty slot and an enemy that is down are left alone. The form left behind pays its EXP.
pub fn enemy_form(ctx: &mut ssd_oracle::Ctx<'_>, slot: u8, unit: u8) -> bool {
    unit_form::change(ctx, u32::from(slot), unit)
}

/// Whether the redirectors are in `table` (the script's entry is the redirector's). A table that was
/// replaced by another one does not have them.
#[must_use]
pub fn installed_in(table: Option<&HookTable>) -> bool {
    table
        .and_then(|table| table.get(families::SCRIPT_KEY))
        .is_some_and(|entry| entry.name == "mod_script")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_entries_exist_run_in_rust_and_cost_nothing() {
        let entries = hook_entries();
        let names: Vec<&str> = entries.iter().map(|entry| entry.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "mod_script",
                "mod_face",
                "mod_message",
                "mod_string",
                "mod_scene_ext",
                "mod_map_header",
                "mod_map_block",
                "mod_map_objects",
                "mod_map_zone",
                "mod_map_reset",
                "mod_map_group",
                "mod_map_palette_879a",
                "mod_map_palette_87c6",
                "mod_map_palette_8e01",
                "mod_map_palette_86db",
                "mod_map_sprite_sets",
                "mod_map_start_x",
                "mod_map_start_y",
                "mod_map_trigger",
                "mod_map_entrance",
                "mod_map_list",
                "mod_map_background",
                "mod_map_background_colours",
                "mod_map_background_own",
                "mod_map_place_98d1",
                "mod_map_place_98e1",
                "mod_map_place_992a",
                "mod_map_place_map",
                "mod_trigger_dispatch",
                "mod_object_talk",
                "mod_object_touch",
                "mod_battle_end",
                "mod_boot",
                "mod_scene_join",
                "mod_story_round",
                "mod_story_attack",
                "mod_story_result",
                "mod_interlude",
                "mod_scene_battle_start",
                "mod_scene_battle_message",
                "mod_command_list",
                "mod_unit_name",
                "mod_enemy_stats",
                "mod_character_stats",
                "mod_party_stats",
                "mod_unit_sprite",
                "mod_unit_anchor",
                "mod_unit_source",
                "mod_back_sprite",
                "mod_back_anchor",
                "mod_back_source",
                "mod_back_pieces",
                "mod_move_pattern",
                "mod_special_move",
                "mod_action_bits",
                "mod_kind",
                "mod_kind_flag",
                "mod_action_byte",
                "mod_action_jump",
                "mod_group_drops",
                "mod_side_anchor",
                "mod_drawn_turn",
                "mod_drawn_party",
                "mod_drawn_enemy",
                "mod_drawn_actor",
                "mod_drawn_target",
                "mod_unit_pieces",
                "mod_unit_staging",
                "mod_side_picture",
                "mod_pose_staged",
                "mod_pose_graphics",
                "mod_pose_layout",
                "mod_attack_name",
                "mod_attack_ki",
                "mod_attack_animation",
                "mod_action_script",
                "mod_attack_flags",
                "mod_group",
                "mod_level_row",
                "mod_level_threshold",
                "mod_cap",
                "mod_cap_check",
                "mod_unit_class_start",
                "mod_unit_class_card",
                "mod_unit_class_refresh",
                "mod_unit_class_draw",
                "mod_unit_defence_level",
                "mod_unit_defence_join",
                "mod_unit_exp_low",
                "mod_unit_exp_high",
                "mod_scouter_place",
                "mod_cast_name",
                "mod_cast_unit",
                "mod_cast_override",
                "mod_cast_level_up",
                "mod_cast_bp_carry",
                "mod_cast_face",
                "mod_battle_face",
                "mod_party_face_row",
                "mod_party_face_window",
                "mod_party_face_battle",
                "mod_party_face_palette",
                "mod_face_palette_c0",
                "mod_face_palette_a0",
                "mod_object_name",
                "mod_object_slot_name",
                "mod_name_slot_index_0",
                "mod_name_slot_index_1",
                "mod_name_slot_index_2",
                "mod_object_attribute_list",
                "mod_object_attribute_add",
                "mod_object_price_box",
                "mod_object_price_sale",
                "mod_object_price_buy",
                "mod_object_picture",
                "mod_object_palette",
                "mod_object_defence",
                "mod_object_like_018b7a",
                "mod_object_like_018bed",
                "mod_object_like_018c29",
                "mod_object_like_018c66",
                "mod_object_like_018d11",
                "mod_object_like_018e23",
                "mod_object_like_018f23",
                "mod_object_like_01a75a",
                "mod_object_like_01ab6c",
                "mod_object_like_01dbe7",
                "mod_object_like_01dc18",
                "mod_object_like_01dc95",
                "mod_object_like_01df2c",
                "mod_object_like_01df51",
                "mod_object_like_01ee05",
                "mod_object_like_01f1a9",
                "mod_object_like_01f289",
                "mod_object_like_03d860",
                "mod_damage_shift",
                "mod_damage_restore",
                "mod_compare_shift",
                "mod_compare_restore",
                "mod_class_shift",
                "mod_class_restore",
                "mod_snapshot_save",
                "mod_snapshot_restore",
                "mod_side_a_copy",
                "mod_side_b_copy",
                "mod_side_a_copy_back",
                "mod_side_b_copy_back",
                "mod_party_compact",
                "mod_party_order",
                "mod_bp_to_roster",
                "mod_bp_from_roster",
                "mod_bp_new_record",
                "mod_bp_temporary",
                "mod_bp_removed",
                "mod_bp_kept_party_split",
                "mod_bp_kept_party_back",
                "mod_bp_kept_party_other",
                "mod_bp_set",
                "mod_bp_aside_split",
                "mod_bp_aside_party",
                "mod_bp_aside_first",
                "mod_bp_aside_back",
                "mod_bp_aside_party_back",
                "mod_bp_aside_first_back",
                "mod_kaioken_boost_start",
                "mod_kaioken_boost_end",
                "mod_kaioken_ki_restore",
                "mod_kaioken_stop_restore",
                "mod_completed_11",
                "mod_completed_12",
                "mod_chapter_title",
                "mod_ssj_kaioken_multiplier",
                "mod_ssj_kaioken_hp_cost",
                "mod_ssj_unit_store_1",
                "mod_ssj_unit_store_2",
                "mod_ssj_unit_store_3",
                "mod_ssj_unit_store_4",
                "mod_ssj_unit_store_5",
                "mod_ssj_unit_store_6",
                "mod_ssj_unit_store_7",
                "mod_ssj_unit_store_8",
                "mod_fp_raditz_goku",
                "mod_fp_raditz_piccolo",
                "mod_fp_encounters",
                "mod_fp_deadline_piccolo",
                "mod_fp_deadline_gohan",
                "mod_fp_ssj_trigger",
                "mod_fp_ssj_build",
                "mod_fp_ginyu_arrival",
                "mod_fp_piccolo_bp_low",
                "mod_fp_piccolo_bp_high",
                "mod_fp_level_up",
                "mod_fp_level_raise",
                "mod_fp_exp_carry",
                "mod_fp_form_builder",
                "mod_fp_story_gift",
                "mod_fp_last_fight_arrival",
                "mod_fp_trial_win",
                "mod_fp_trial_exp_carry",
                "mod_fp_porunga_card",
                "mod_fp_porunga_wish",
                "mod_fp_porunga_level",
                "mod_fp_kaioken_level",
                "mod_fp_raise_bp_carry",
                "mod_fp_exp_to_next",
                "mod_fp_knock_out_award",
                "mod_enemy_scaling_stats",
                "mod_enemy_scaling_exp",
                "mod_enemy_scaling_pick",
                "mod_enemy_scaling_floor",
                "mod_enemy_scaling_lethal",
                "mod_enemy_scaling_ginyu",
                "mod_enemy_scaling_judge",
                "mod_party_guru",
                "mod_party_porunga_level",
                "mod_party_lunch",
                "mod_party_pick_use",
                "mod_party_pick_effect",
                "mod_vegeta_obeys",
                "mod_super_saiyan_card",
                "mod_super_saiyan_ki",
                "mod_super_saiyan_menu",
                "mod_super_saiyan_clear",
                "mod_super_saiyan_done",
                "mod_super_saiyan_line",
                "mod_super_saiyan_form",
                "mod_super_saiyan_draw",
                "mod_super_saiyan_pose",
                "mod_super_saiyan_fallen",
                "mod_battle_money",
                "mod_absorb_ki",
                "mod_absorb_names",
                "mod_endless_ki_pay",
                "mod_endless_ki_party_move",
                "mod_endless_ki_enemy_move",
                "mod_attack_stun",
                "mod_attack_drain_message",
                "mod_form_aim_blow",
                "mod_form_aim_strike",
                "mod_form_aim_special",
                "mod_form_aim_counter",
                "mod_move_load_party",
                "mod_move_load_enemy",
                "mod_move_turn",
                "mod_move_menu",
                "mod_move_order",
                "mod_smart_auto",
                "mod_unit_drops",
                "mod_weighted_exp",
                "mod_weighted_tie_best",
                "mod_weighted_tie_keep",
                "mod_quick_win_decide",
                "mod_quick_win_round",
                "mod_quick_win_loaded",
                "mod_wide_hud_a",
                "mod_wide_hud_b",
                "mod_wide_party_bp",
                "mod_wide_enemy_bp",
                "mod_wide_member_block",
                "mod_wide_level",
                "mod_wide_message",
                "mod_wide_trial_message",
                "mod_wide_number",
                "mod_wide_command",
                "mod_wide_hp_ki",
                "mod_wide_item_hp",
                "mod_wide_list_ki",
                "mod_wide_effect_ki",
                "mod_wide_item_bp",
                "mod_wide_effect_bp",
                "mod_wide_exp",
                "mod_wide_panel_ki",
                "mod_wide_panel_start",
                "mod_wide_panel_card",
                "mod_add_saturates_01dd3d",
                "mod_add_saturates_01de32",
                "mod_add_saturates_01de68",
                "mod_add_saturates_01deb9",
                "mod_add_saturates_01deef",
                "mod_add_saturates_01e4e7",
                "mod_add_saturates_01e502",
                "mod_add_saturates_01e46d",
                "mod_add_saturates_0089f4",
                "mod_add_saturates_03857c",
                "mod_add_saturates_max_ki",
                "mod_wide_hp_bar",
                "mod_wide_form_tenth",
                "mod_wide_form_tenfold",
                "mod_wide_power_up",
                "mod_wide_party_sum",
                "mod_wide_enemy_sum",
                "mod_wide_largest",
                "mod_wide_auto",
                "mod_wide_auto_bomb",
                "mod_wide_escape",
                "mod_wide_rage",
                "mod_wide_rage_enemy",
                "mod_wide_counter",
                "mod_wide_both_sides",
                "mod_wide_copy",
                "mod_wide_boost",
                "mod_wide_wish_snapshot",
                "mod_wide_wish_bp",
                "mod_wide_count_up",
                "mod_wide_scouter",
                "mod_scouter_reads_whole",
                "mod_field_set_tiles",
                "mod_field_set_walk",
                "mod_field_set_ground",
                "mod_field_set_palette",
                "mod_field_set_cycle",
                "mod_shop_stock",
                "mod_shop_sell",
                "mod_shop_refuse",
                "mod_shop_face",
                "mod_shop_counter",
                "mod_gravity_select",
                "mod_scene_fade",
                "mod_music",
                "mod_music_title",
                "mod_music_title_demo",
                "mod_map_camera",
            ]
        );
        for entry in &entries {
            assert_eq!(entry.mode, HookMode::Patch, "{}", entry.name);
            assert_eq!(entry.cycles, Some(0), "{}", entry.name);
            assert!(matches!(entry.action, HookAction::Routine { .. }), "{}", entry.name);
        }
        assert_eq!(
            entry_points(),
            [
                families::SCRIPT_KEY,
                families::FACE_KEY,
                families::MESSAGE_KEY,
                families::STRING_KEY,
                scene_ext::DISPATCH_KEY,
                maps::HEADER_KEY,
                maps::BLOCK_KEY,
                maps::OBJECTS_KEY,
                maps::ZONE_KEY,
                maps::RESET_KEY,
                maps::GROUP_KEY,
                maps::PALETTE_KEYS[0],
                maps::PALETTE_KEYS[1],
                maps::PALETTE_KEYS[2],
                maps::PALETTE_KEYS[3],
                maps::SPRITE_SETS_KEY,
                maps::START_X_KEY,
                maps::START_Y_KEY,
                maps::TRIGGER_KEY,
                maps::ENTRANCE_KEY,
                maps::LIST_KEY,
                maps::BACKGROUND_KEYS[0],
                maps::BACKGROUND_KEYS[1],
                maps::BACKGROUND_KEYS[2],
                maps::PLACE_KEYS[0],
                maps::PLACE_KEYS[1],
                maps::PLACE_KEYS[2],
                maps::PLACE_MAP_KEY,
                triggers::DISPATCH_KEY,
                talk::TALK_KEY,
                contact::CONTACT_KEY,
                scene_ext::BATTLE_END_KEY,
                scene_ext::BOOT_KEY,
                scene_ext::JOIN_KEY,
                story_battle::ROUND_KEY,
                story_battle::ATTACK_KEY,
                story_battle::DECIDE_KEY,
                interludes::DISPATCH_KEY,
                scene_ext::SCENE_START_KEY,
                scene_ext::SCENE_MESSAGE_KEY,
                tables::COMMAND_LIST_KEY,
                tables::UNIT_NAME_KEY,
                tables::ENEMY_STATS_KEY,
                tables::CHARACTER_STATS_KEY,
                tables::PARTY_STATS_KEY,
                tables::SPRITE_KEY,
                tables::UNIT_ANCHOR_KEY,
                tables::UNIT_SOURCE_KEY,
                tables::BACK_SPRITE_KEY,
                tables::BACK_ANCHOR_KEY,
                tables::BACK_SOURCE_KEY,
                tables::BACK_PIECES_KEY,
                tables::MOVE_PATTERN_KEY,
                tables::SPECIAL_MOVE_KEY,
                tables::ACTION_BITS_KEY,
                tables::KIND_KEYS[0],
                tables::KIND_KEYS[1],
                tables::ACTION_BYTE_KEYS[0],
                tables::ACTION_BYTE_KEYS[1],
                tables::DROPS_KEY,
                tables::SIDE_ANCHOR_KEY,
                tables::DRAWN_AS_KEYS[0],
                tables::DRAWN_AS_KEYS[1],
                tables::DRAWN_AS_KEYS[2],
                tables::DRAWN_AS_KEYS[3],
                tables::DRAWN_AS_KEYS[4],
                tables::UNIT_PIECES_KEY,
                tables::UNIT_STAGING_KEY,
                tables::SIDE_PICTURE_KEY,
                tables::POSE_STAGED_KEY,
                tables::POSE_GRAPHICS_KEY,
                tables::POSE_LAYOUT_KEY,
                tables::ATTACK_NAME_KEY,
                tables::ATTACK_KI_KEY,
                tables::ATTACK_ANIMATION_KEY,
                tables::ACTION_SCRIPT_KEY,
                tables::ATTACK_FLAGS_KEY,
                tables::GROUP_KEY,
                tables::LEVEL_ROW_KEY,
                tables::LEVEL_THRESHOLD_KEY,
                tables::CAP_KEY,
                tables::CAP_CHECK_KEY,
                tables::CLASS_START_KEY,
                tables::CLASS_CARD_KEY,
                tables::CLASS_REFRESH_KEY,
                tables::CLASS_DRAW_KEY,
                tables::DEFENCE_LEVEL_KEY,
                tables::DEFENCE_JOIN_KEY,
                tables::EXP_LOW_KEY,
                tables::EXP_HIGH_KEY,
                tables::SCOUTER_PLACE_KEY,
                cast::NAME_KEY,
                cast::UNIT_KEY,
                cast::OVERRIDE_KEY,
                cast::LEVEL_UP_KEY,
                cast::BP_CARRY_KEY,
                cast::FACE_KEY,
                cast::BATTLE_FACE_KEY,
                cast::PARTY_ROW_KEY,
                cast::PARTY_PICTURE_KEYS[0],
                cast::PARTY_PICTURE_KEYS[1],
                cast::PARTY_PALETTE_KEY,
                cast::FACE_PALETTE_KEYS[0],
                cast::FACE_PALETTE_KEYS[1],
                objects::NAME_KEY,
                objects::SLOT_NAME_KEY,
                objects::SLOT_INDEX_KEYS[0],
                objects::SLOT_INDEX_KEYS[1],
                objects::SLOT_INDEX_KEYS[2],
                objects::ATTRIBUTE_LIST_KEY,
                objects::ATTRIBUTE_ADD_KEY,
                objects::PRICE_BOX_KEY,
                objects::PRICE_SALE_KEY,
                objects::PRICE_BUY_KEY,
                objects::PICTURE_KEY,
                objects::PALETTE_KEY,
                objects::DEFENCE_KEY,
                objects::BEHAVIOUR_KEYS[0],
                objects::BEHAVIOUR_KEYS[1],
                objects::BEHAVIOUR_KEYS[2],
                objects::BEHAVIOUR_KEYS[3],
                objects::BEHAVIOUR_KEYS[4],
                objects::BEHAVIOUR_KEYS[5],
                objects::BEHAVIOUR_KEYS[6],
                objects::BEHAVIOUR_KEYS[7],
                objects::BEHAVIOUR_KEYS[8],
                objects::BEHAVIOUR_KEYS[9],
                objects::BEHAVIOUR_KEYS[10],
                objects::BEHAVIOUR_KEYS[11],
                objects::BEHAVIOUR_KEYS[12],
                objects::BEHAVIOUR_KEYS[13],
                objects::BEHAVIOUR_KEYS[14],
                objects::BEHAVIOUR_KEYS[15],
                objects::BEHAVIOUR_KEYS[16],
                objects::BEHAVIOUR_KEYS[17],
                bp_damage::ENTRY_KEY,
                bp_damage::EXIT_KEY,
                bp_damage::COMPARE_KEYS[0].0,
                bp_damage::COMPARE_KEYS[0].1,
                bp_damage::COMPARE_KEYS[1].0,
                bp_damage::COMPARE_KEYS[1].1,
                bp_copies::SNAPSHOT_SAVE_KEY,
                bp_copies::SNAPSHOT_RESTORE_KEY,
                bp_copies::SIDE_A_COPY_KEY,
                bp_copies::SIDE_B_COPY_KEY,
                bp_copies::SIDE_A_COPY_BACK_KEY,
                bp_copies::SIDE_B_COPY_BACK_KEY,
                bp_copies::COMPACT_KEY,
                bp_copies::ORDER_KEY,
                bp_roster::TO_ROSTER_KEY,
                bp_roster::FROM_ROSTER_KEY,
                bp_roster::NEW_RECORD_KEY,
                bp_roster::TEMPORARY_KEY,
                bp_roster::REMOVED_KEY,
                bp_roster::KEPT_PARTY_KEYS[0],
                bp_roster::KEPT_PARTY_KEYS[1],
                bp_roster::KEPT_PARTY_KEYS[2],
                bp_roster::SET_BP_KEY,
                bp_roster::ASIDE_COPIES[0].0,
                bp_roster::ASIDE_COPIES[1].0,
                bp_roster::ASIDE_COPIES[2].0,
                bp_roster::ASIDE_COPIES[3].0,
                bp_roster::ASIDE_COPIES[4].0,
                bp_roster::ASIDE_COPIES[5].0,
                bp_kaioken::BOOST_START_KEY,
                bp_kaioken::BOOST_END_KEY,
                bp_kaioken::KI_RESTORE_KEY,
                bp_kaioken::STOP_RESTORE_KEY,
                chapter::ENDING_11,
                chapter::ENDING_12,
                chapter::TITLE_KEY,
                features::SSJ_MULTIPLIER_KEY,
                features::SSJ_HP_COST_KEY,
                features::SSJ_UNIT_STORE_KEYS[0],
                features::SSJ_UNIT_STORE_KEYS[1],
                features::SSJ_UNIT_STORE_KEYS[2],
                features::SSJ_UNIT_STORE_KEYS[3],
                features::SSJ_UNIT_STORE_KEYS[4],
                features::SSJ_UNIT_STORE_KEYS[5],
                features::SSJ_UNIT_STORE_KEYS[6],
                features::SSJ_UNIT_STORE_KEYS[7],
                progression::RADITZ_GOKU_KEY,
                progression::RADITZ_PICCOLO_KEY,
                progression::ENCOUNTER_KEY,
                progression::DEADLINE_PICCOLO_KEY,
                progression::DEADLINE_GOHAN_KEY,
                progression::SSJ_TRIGGER_KEY,
                progression::SSJ_BUILD_KEY,
                progression::GINYU_KEY,
                progression::PICCOLO_BP_LOW_KEY,
                progression::PICCOLO_BP_HIGH_KEY,
                levels::LEVEL_UP_KEY,
                levels::RAISE_KEY,
                levels::EXP_CARRY_KEY,
                levels::FORM_KEY,
                levels::GIFT_KEY,
                levels::ARRIVAL_KEY,
                levels::TRIAL_WIN_KEY,
                levels::TRIAL_EXP_KEY,
                levels::CARD_KEY,
                levels::WISH_KEY,
                levels::WISH_LEVEL_KEY,
                levels::KAIOKEN_LEVEL_KEY,
                levels::RAISE_CARRY_KEY,
                levels::EXP_NEXT_KEY,
                levels::AWARD_CALL_KEY,
                scaling::STATS_KEY,
                scaling::EXP_KEY,
                scaling::PICK_KEY,
                scaling::FLOOR_KEY,
                scaling::LETHAL_KEY,
                scaling::GINYU_KEY,
                scaling::JUDGE_KEY,
                party_boosts::GURU_KEY,
                party_boosts::PORUNGA_KEY,
                party_boosts::LUNCH_KEY,
                party_boosts::USE_KEY,
                party_boosts::EFFECT_KEY,
                features::OBEY_KEY,
                super_saiyan::TRIGGER_KEY,
                super_saiyan::KI_KEY,
                super_saiyan::MENU_KEY,
                super_saiyan::CLEAR_KEY,
                super_saiyan::DONE_KEY,
                super_saiyan::LINE_KEY,
                super_saiyan::FORM_KEY,
                super_saiyan::DRAW_KEY,
                super_saiyan::POSE_KEY,
                super_saiyan::FALLEN_KEY,
                battle_money::PAY_KEY,
                androids::ABSORB_KEY,
                androids::NAMES_KEY,
                androids::PAY_KEY,
                androids::AFFORD_KEYS[0].0,
                androids::AFFORD_KEYS[1].0,
                cell::STUN_KEY,
                cell::MESSAGE_KEY,
                forms::ACCURACY_KEYS[0],
                forms::ACCURACY_KEYS[1],
                forms::ACCURACY_KEYS[2],
                forms::COUNTER_KEY,
                moves::LOAD_KEYS[0],
                moves::LOAD_KEYS[1],
                moves::TURN_KEY,
                moves::MENU_KEY,
                order::KEY,
                smart_auto::KEY,
                drops::DROP_KEY,
                drops::EXP_KEY,
                drops::TIE_KEYS[0],
                drops::TIE_KEYS[1],
                quick_win::DECIDE_KEY,
                quick_win::ROUND_KEY,
                quick_win::LOADED_KEY,
                wide_numbers::HUD_KEYS[0],
                wide_numbers::HUD_KEYS[1],
                wide_numbers::PARTY_BP_KEY,
                wide_numbers::ENEMY_BP_KEY,
                wide_numbers::MEMBER_BLOCK_KEY,
                wide_numbers::LEVEL_KEY,
                wide_numbers::MESSAGE_KEY,
                wide_numbers::TRIAL_MESSAGE_KEY,
                wide_numbers::NUMBER_KEY,
                wide_numbers::COMMAND_KEY,
                wide_numbers::FOUR_DIGIT_KEYS[0].0,
                wide_numbers::FOUR_DIGIT_KEYS[1].0,
                wide_numbers::PARTY_KI_KEY,
                wide_numbers::FOUR_DIGIT_KEYS[2].0,
                wide_numbers::OTHER_BP_KEYS[0].0,
                wide_numbers::OTHER_BP_KEYS[1].0,
                wide_numbers::EXP_KEY,
                wide_numbers::PANEL_KI_KEY,
                wide_numbers::PANEL_START_KEY,
                wide_numbers::PANEL_CARD_KEY,
                0x01_DD3D,
                0x01_DE32,
                0x01_DE68,
                0x01_DEB9,
                0x01_DEEF,
                0x01_E4E7,
                0x01_E502,
                0x01_E46D,
                0x00_89F4,
                0x03_857C,
                0x05_9345,
                0x01_AFE4,
                0x05_A548,
                0x05_A620,
                0x05_A725,
                0x03_807F,
                0x03_80B4,
                0x03_82C9,
                0x03_8D01,
                0x03_8D75,
                0x03_80CA,
                0x05_AC4D,
                0x05_AC7B,
                0x05_BCF2,
                0x05_DDD1,
                0x05_D389,
                0x01_DF87,
                0x01_E4AB,
                0x01_E4BE,
                0x01_E568,
                0x01_E6BD,
                0x01_E709,
                field_set::TILES_KEY,
                field_set::WALK_KEY,
                field_set::GROUND_KEY,
                field_set::PALETTE_KEY,
                field_set::CYCLE_KEY,
                shops::STOCK_KEY,
                shops::SELL_KEY,
                shops::REFUSE_KEY,
                shops::FRAME_KEY,
                shops::COUNTER_KEY,
                gravity::SELECT_KEY,
                scene_ext::FADE_UPLOAD_KEY,
                music::SEND_KEY,
                music::TITLE_SONG_KEYS[0],
                music::TITLE_SONG_KEYS[1],
                maps::CAMERA_KEY,
            ]
        );
    }

    #[test]
    fn the_scene_extension_hook_is_the_dispatch_with_an_8_bit_accumulator() {
        let entries = hook_entries();
        let scene = entries.iter().find(|entry| entry.name == "mod_scene_ext").unwrap();
        assert_eq!(scene.key, 0x03_AC41);
        assert_eq!(scene.entry_m8, Some(true));
        assert_eq!(scene.entry_x8, None, "the wrapper does not use the index widths");
        assert_eq!(scene.cycles, Some(0));
        assert_eq!(scene.mode, HookMode::Patch);
    }

    /// The table keeps one entry a key: a second redirector at an address would replace the first without a word.
    #[test]
    fn no_two_redirectors_share_a_key() {
        let mut keys = entry_points();
        keys.sort_unstable();
        let shared: Vec<String> =
            keys.windows(2).filter(|w| w[0] == w[1]).map(|w| format!("${:06X}", w[0])).collect();
        assert!(shared.is_empty(), "{shared:?}");
    }

    #[test]
    fn no_redirector_key_is_a_cheat_key() {
        let cheats = crate::cheats::entry_points();
        for key in entry_points() {
            assert!(!cheats.contains(&key), "${key:06X} is a cheat's key");
        }
    }

    #[test]
    fn install_puts_the_redirectors_in_the_table_and_installed_in_finds_them() {
        let mut table = HookTable::new();
        assert!(!installed_in(Some(&table)), "an empty table has none");
        install(&mut table);
        assert!(installed_in(Some(&table)));
        assert!(!installed_in(None));
        assert_eq!(
            table.get(families::FACE_KEY).map(|entry| entry.name.as_str()),
            Some("mod_face")
        );
    }
}
