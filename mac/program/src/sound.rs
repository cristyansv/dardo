//! What the app hears and says on this Mac.

use std::cell::{OnceCell, RefCell};

use freefall_app::Running;
use freefall_voice::{Heard, Microphone, Others, Player, Reader};
use futures_util::FutureExt;
use futures_util::future::LocalBoxFuture;
use tokio::sync::mpsc::UnboundedReceiver;

/// Nobody hears the voice of a model before there is one to play.
#[derive(Default)]
pub struct Sound {
    player: OnceCell<Player>,
    reader: RefCell<Option<Aloud>>,
}

struct Aloud {
    voice: Option<String>,
    rate: f64,
    reader: Reader,
}

impl freefall_app::Sound for Sound {
    fn listen(&self, input: Option<&str>) -> (Running, UnboundedReceiver<Heard>) {
        let (microphone, heard) = Microphone::open(input);
        (Box::new(microphone), heard)
    }

    fn others(&self) -> (Running, UnboundedReceiver<Vec<String>>) {
        let (others, names) = Others::watch();
        (Box::new(others), names)
    }

    fn play(&self, samples: &[i16]) {
        self.player.get_or_init(Player::new).play(samples);
    }

    fn read(&self, text: &str, voice: Option<&str>, rate: f64) {
        let mut reader = self.reader.borrow_mut();
        // A voice takes its time to load.
        let is_another = |aloud: &mut Aloud| aloud.voice.as_deref() != voice || aloud.rate != rate;
        reader.take_if(is_another);
        let aloud = reader.get_or_insert_with(|| Aloud {
            voice: voice.map(str::to_owned),
            rate,
            reader: Reader::new(voice, rate),
        });
        aloud.reader.say(text);
    }

    fn hush(&self) {
        if let Some(player) = self.player.get() {
            player.flush();
        }
        if let Some(aloud) = &*self.reader.borrow() {
            aloud.reader.stop();
        }
    }

    fn transcribe(&self, samples: Vec<i16>, language: &str) -> LocalBoxFuture<'static, Result<String, String>> {
        let language = language.to_owned();
        async move { freefall_voice::transcribe(&samples, &language).await }.boxed_local()
    }
}
