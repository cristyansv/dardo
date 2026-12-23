//! The record of what they ask for: the brain writes it, and they say whether.

use freefall_data::Record;

use super::*;

/// What the brain was told about it since the last time.
fn told(world: &World) -> Vec<bool> {
    let heard = world.brain().heard().into_iter();
    heard
        .filter_map(|event| match event {
            ClientEvent::RecordSet(record) => Some(record.on),
            _ => None,
        })
        .collect()
}

#[tokio::test(flavor = "local")]
async fn nobody_keeps_one_before_they_want_it() {
    let mut world = World::new();
    world.start();
    world.until(|view| view.doing.is_some()).await;
    assert_eq!(told(&world), [false]);
    world.change(|settings| settings.record = true).await;
    assert_eq!(told(&world), [true]);
    world.change(|settings| settings.speaks = true).await;
    assert_eq!(told(&world), [false; 0]);
    // The next session hears of it, too.
    world.brain().refuse("It ran out of memory.");
    world.until(|view| view.problem.is_some()).await;
    world.wish(Wish::Ask("open Notes".into())).await;
    world.until(|view| view.doing.is_some()).await;
    assert_eq!(told(&world), [true]);
}

#[tokio::test(flavor = "local")]
async fn it_goes_when_they_want_none_and_with_all_the_rest() {
    let world = World::ready().await;
    let data = Config::load(Sources {
        env: world.env.clone(),
        ..Sources::default()
    });
    let folder = data.unwrap().data_dir;
    let record = Record::in_folder(&folder).path().to_owned();
    let write = || {
        fs::create_dir_all(&folder).unwrap();
        fs::write(&record, "{}\n").unwrap();
    };
    world.change(|settings| settings.record = true).await;
    assert!(world.view().keeps_anything());
    write();
    world.wish(Wish::Forget).await;
    assert!(
        !record.exists() && world.view().settings.record,
        "the next order is in it"
    );
    write();
    world.change(|settings| settings.record = false).await;
    assert!(!record.exists() && !world.view().keeps_anything());
    assert_eq!(world.scene().bubble, None);
    // A folder in its place cannot be deleted as a file is.
    fs::create_dir_all(record.join("full")).unwrap();
    for wish in [Wish::Forget, Wish::Change(Box::new(|settings| settings.record = true))] {
        world.wish(wish).await;
    }
    let says = world.scene().bubble.expect("it says so");
    assert!(says.contains("cannot delete the record"), "{says}");
}
