//! What they say is recorded while they want that, and goes after some days.

use freefall_data::Recordings;
use freefall_kernel::phrases::Phrase;

use super::*;

fn folder(world: &World) -> PathBuf {
    world.places().folder.join("voice")
}

/// Three seconds of sound.
fn phrase(words: &str, began: SystemTime, microphone: String) -> Phrase {
    Phrase {
        began,
        before: vec![0; 24_000].into(),
        sound: vec![1; 48_000].into(),
        rate: 24_000,
        words: Ok(words.into()),
        took: Duration::from_millis(100),
        microphone,
    }
}

/// The brain that is there now heard this. Whatever comes of it has come.
async fn say(world: &World, words: &str) {
    let phrases = world.brains.started().last().unwrap().phrases.clone();
    phrases.tell(phrase(words, SystemTime::now(), phrases.microphone()));
    later(Duration::from_secs(1)).await;
}

/// Time stands still while something is written.
async fn later(time: Duration) {
    sleep(time).await;
    settle().await;
}

async fn records(world: &World, on: bool) {
    world.change(move |settings| settings.records_voice = on).await;
}

/// Of each that is there.
fn listed(world: &World, what: &str) -> Vec<String> {
    let list = fs::read_to_string(folder(world).join("voice.jsonl")).unwrap_or_default();
    let lines = list.lines().map(|line| serde_json::from_str::<Value>(line).unwrap());
    lines.map(|line| line[what].as_str().unwrap().to_owned()).collect()
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn it_is_recorded_only_while_they_want_that() {
    let world = World::ready().await;
    say(&world, "before").await;
    assert!(!folder(&world).exists());
    records(&world, true).await;
    say(&world, "open the mail").await;
    say(&world, "").await;
    assert_eq!(listed(&world, "heard"), ["open the mail", ""]);
    assert_eq!(world.view().recorded.as_secs(), 6);
    records(&world, false).await;
    say(&world, "after").await;
    assert_eq!(listed(&world, "heard"), ["open the mail", ""], "they look at them now");
    assert_eq!(world.view().recorded.as_secs(), 6);
    assert_eq!(
        (world.brains.started().len(), world.brain().sessions()),
        (1, 1),
        "nothing begins anew"
    );
    world.wish(Wish::DeleteRecordings).await;
    later(Duration::from_secs(1)).await;
    assert!(!folder(&world).exists() && world.view().recorded.is_zero());
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn it_says_which_microphone_heard_them_whoever_thinks() {
    let mut world = World::live();
    world.settings.records_voice = true;
    world.start();
    world.until(|view| view.doing.is_some()).await;
    settle().await;
    world.sound.tell(Heard::Opened("AirPods".into()));
    settle().await;
    say(&world, "tierra").await;
    // They go back into their case.
    world.sound.tell(Heard::Opened("MacBook Pro Microphone".into()));
    settle().await;
    world.change(|settings| settings.model = Some(GEMINI.into())).await;
    assert_eq!(world.brains.started().len(), 2);
    say(&world, "cierra").await;
    assert_eq!(listed(&world, "heard"), ["tierra", "cierra"]);
    assert_eq!(listed(&world, "microphone"), ["AirPods", "MacBook Pro Microphone"]);
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn the_old_ones_go_whether_they_record_or_not() {
    let mut world = World::new();
    let recordings = Recordings::in_folder(folder(&world));
    let began = |days: u64| SystemTime::now() - Duration::from_secs(days * 24 * 3600);
    let keep = |words, days| {
        let phrase = phrase(words, began(days), String::new());
        recordings.keep(&phrase, phrase.began).unwrap();
    };
    keep("last week", 8);
    keep("this week", 3);
    world.start();
    later(Duration::from_secs(1)).await;
    assert_eq!(listed(&world, "heard"), ["this week"]);
    assert_eq!(world.view().recorded.as_secs(), 3);
    // It goes on for days.
    recordings.delete().unwrap();
    keep("last week, too", 8);
    keep("this week, too", 3);
    later(Duration::from_secs(2 * 3600)).await;
    assert_eq!(listed(&world, "heard"), ["this week, too"]);
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn delete_all_takes_the_recordings_too() {
    let world = World::ready().await;
    records(&world, true).await;
    say(&world, "open the mail").await;
    assert!(folder(&world).exists() && world.view().keeps_anything());
    world.wish(Wish::Forget).await;
    later(Duration::from_secs(1)).await;
    assert!(!folder(&world).exists() && !world.view().keeps_anything());
    assert!(
        world.view().settings.records_voice,
        "what they say from now on is recorded"
    );
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn when_it_cannot_be_written_they_hear_of_it_once() {
    let world = World::ready().await;
    records(&world, true).await;
    fs::write(folder(&world), "").unwrap();
    say(&world, "open the mail").await;
    let says = world.scene().bubble.expect("it says so");
    assert!(says.starts_with("Freefall could not save what you say: "), "{says}");
    assert!(
        !world.view().settings.records_voice,
        "and it does not say that it records"
    );
}
