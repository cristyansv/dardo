mod app;
mod corners;
mod hotkeys;
mod list;
mod look;
mod run;
mod seconds;
mod sheet;
mod speed;
mod stage;
mod whole;

use std::env;

use objc2::MainThreadMarker;
use objc2::rc::autoreleasepool;

type Test = (&'static str, fn(MainThreadMarker));

macro_rules! tests {
    ($($module:ident: $($test:ident)*;)*) => {
        &[$($((stringify!($test), $module::$test)),*),*]
    };
}

const TESTS: &[Test] = tests! {
    sheet:
        a_field_keeps_its_text_its_selection_and_the_keyboard
        a_hint_is_as_high_as_what_is_written_in_its_place
        a_cleared_field_is_empty
        what_the_user_does_reaches_the_page
        a_control_shows_what_the_user_did_until_there_is_news
        two_options_may_have_the_same_name
        keys_to_press_are_seen_as_a_picture_and_heard_as_words
        a_row_with_keys_is_as_high_as_the_others_and_touches_none
        what_a_switch_is_for_stands_under_it_and_is_spoken_as_its_help
        there_is_more_under_the_pointer_and_for_who_hears_it
        more_of_a_row_is_the_help_of_what_one_uses_in_it
        every_note_ends_at_the_edge
        every_control_has_a_name_to_be_spoken;
    seconds:
        a_click_on_a_sign_takes_a_second_away_or_adds_one
        the_arrows_set_the_seconds_and_other_keys_go_on
        voice_over_says_the_seconds_and_sets_them
        who_reads_from_the_right_has_more_at_the_left
        a_sign_that_leads_nowhere_is_grey
        both_signs_are_sharp_also_with_few_pixels
        the_seconds_stay_as_the_user_set_them_until_there_is_news;
    list:
        a_long_list_makes_only_the_rows_one_sees
        a_row_that_is_chosen_tells_the_page_and_no_other_does
        a_list_stays_where_one_scrolled_it
        a_line_of_the_history_fits_wherever_it_stands;
    whole:
        nothing_is_cut_off
        the_most_that_a_day_can_use_fits_in_the_menu
        everything_one_can_use_has_a_name_to_be_spoken
        a_window_is_as_high_as_its_page;
    corners:
        the_line_around_the_box_follows_its_corners;
    app:
        the_shortcut_opens_the_box_under_the_menu_bar_and_closes_it
        the_box_grows_downwards_for_what_is_wrong
        the_arrows_and_return_do_what_they_do_in_a_menu
        the_box_closes_with_esc_and_when_they_go_elsewhere
        the_click_that_closes_the_box_does_not_open_it_again
        the_menus_have_the_keys_that_one_expects_in_a_field
        a_window_shows_what_is_new_only_while_it_is_open
        the_settings_find_out_what_they_show
        what_takes_a_moment_comes_later
        permissions_are_looked_at_for_as_long_as_they_show
        the_first_steps_open_by_themselves_and_go
        the_first_row_of_the_menu_opens_them_again
        the_app_hears_that_there_is_no_icon
        the_next_keys_are_the_new_shortcut
        it_does_not_go_on_listening_when_the_keys_they_hold_change
        the_app_hears_that_macos_dictates_with_the_same_keys
        the_app_hears_that_somebody_else_has_our_keys
        what_is_sent_is_there_to_read_again
        the_history_opens_from_the_settings
        the_history_opens_where_the_chosen_one_is
        nobody_wishes_for_anything_after_they_quit;
    hotkeys:
        a_key_of_ours_is_told_when_it_goes_down_and_up
        a_key_may_change_the_keys;
    run:
        the_program_ends_once_the_app_has_put_everything_back
        the_program_does_not_wait_forever_for_the_app
        the_program_ends_with_the_app
        the_app_opens_again_when_system_settings_quits_it;
};

const MEASURES: &[Test] = tests! {
    speed:
        how_long_the_box_takes_to_open
        how_long_a_long_history_takes_to_open
        what_runs_while_nothing_changes;
};

pub fn main() {
    let words: Vec<String> = env::args().skip(1).collect();
    let mtm = MainThreadMarker::new().expect("a program begins on its main thread");
    run::as_a_child(&words, mtm);
    let tests = match words.iter().any(|word| word == "--ignored") {
        true => MEASURES,
        false => TESTS,
    };
    let wanted = words.iter().find(|word| !word.starts_with('-'));
    for (name, test) in tests {
        if wanted.is_none_or(|wanted| name.contains(wanted)) {
            autoreleasepool(|_| test(mtm));
            println!("{name}: ok");
        }
    }
}
