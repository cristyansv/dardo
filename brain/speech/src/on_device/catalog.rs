//! The speech models Freefall runs itself, each pinned to one revision of its
//! public repository. They are in order of how well they understood real
//! phrases, so the first is the default.
//!
//! Canary and Whisper on the CPU were measured too and left out: every model
//! here beat them on accuracy and time. Languages none of these know are for
//! whisper.cpp's server (`stt = "whisper-local"`), which runs on the GPU.

use std::fmt;

/// How a model's graphs are run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Family {
    Cohere,
    /// `graphs`: the folder of its two graphs inside the model's folder.
    Parakeet {
        graphs: &'static str,
    },
}

#[derive(Debug)]
pub struct SpeechModel {
    /// What the settings name.
    pub spec: &'static str,
    pub title: &'static str,
    /// What it is good at, for whoever has to pick one.
    pub about: &'static str,
    /// Must be told the language, one of these. Empty: it hears which it is.
    pub languages: &'static [&'static str],
    #[cfg_attr(not(feature = "engine"), expect(dead_code, reason = "nothing runs it"))]
    pub(crate) family: Family,
    pub(crate) folder: &'static str,
    pub(crate) repo: &'static str,
    pub(crate) revision: &'static str,
    pub(crate) files: &'static [ModelFile],
}

/// A file as it is named in the repository and in the model's folder.
#[derive(Debug)]
pub(crate) struct ModelFile {
    pub name: &'static str,
    pub bytes: u64,
    pub sha256: &'static str,
}

impl SpeechModel {
    pub fn bytes(&self) -> u64 {
        self.files.iter().map(|f| f.bytes).sum()
    }
}

const fn file(name: &'static str, bytes: u64, sha256: &'static str) -> ModelFile {
    ModelFile { name, bytes, sha256 }
}

/// None in a Freefall without the engine that runs them.
pub static MODELS: &[SpeechModel] = if cfg!(feature = "engine") { ALL } else { &[] };

/// For somebody who has none.
pub const HOW_TO_GET_ONE: &str = if cfg!(feature = "engine") {
    "Download one in Settings > Voice, or run: freefall speech-model install"
} else {
    "This Freefall runs none itself: start whisper.cpp's whisper-server and set stt to whisper-local"
};

#[rustfmt::skip] // One file per line.
const ALL: &[SpeechModel] = &[
    SpeechModel {
        spec: "cohere:transcribe-2-nano",
        title: "Cohere Transcribe Nano",
        about: "Understands best. 14 languages, and it has to know which.",
        languages: &["es", "en", "fr", "de", "it", "pt", "nl", "pl", "el", "ar", "ja", "ko", "zh", "vi"],
        family: Family::Cohere,
        folder: "cohere-transcribe-2.0-nano-onnx",
        repo: "melser/cohere-transcribe-2.0-nano-onnx",
        revision: "8b08c53298bcb9277bd25bdc16f86126a27a9449",
        files: &[
            file("frontend.f32", 133_184, "9146ac7cbdcc9daa9d28e4ef7ee9959b44a6990a30e8af2698ead4ab49176f9f"),
            file("tokenizer.json", 1_816_684, "e1d0e811976d86979b8d4320d26b52c626b45588b1d9bb39846613bdb054fee5"),
            file("cache_init/model.onnx", 13_286, "32736cb129c7929aa5b2e37ae864981eff86832c7e66c1f39ed1c873d48e0f15"),
            file("cache_init/model.onnx.data", 5_734_400, "d9b3bc0ec71c2166733d0c6bf0bd11cdbf305ea2d50c0f1c997e2ae6b8d1a438"),
            file("decoder/model.onnx", 81_613, "217598cecc5bd27cfea934d73c6985d8e603d95500629db2e4116bbcd30f8ca4"),
            file("decoder/model.onnx.data", 103_862_272, "d920308c540eda9bbd5b704ceb0abfc4bc89c8621c86903418baf24c3a786369"),
            file("encoder/model.onnx", 525_638, "843be8dcae072d316b6f6bbe3fe2f11ecf5c61db4d467d23479d3a155478d364"),
            file("encoder/model.onnx.data", 369_399_808, "8447360f0ff3d0996b83f4864ff0e4a01649c5e06225a7fa4a8b222d72f22870"),
            file("manifest.json", 19_392, "fe3f063d2258a27134566fab12b2c003671ca0dec66fd292781956a0c2a1b14e"),
        ],
    },
    // Parakeet v3, trained further by Moondream for the same graphs.
    SpeechModel {
        spec: "parakeet:ultra",
        title: "Parakeet Ultra",
        about: "The quickest. Hears which of 25 European languages it is.",
        languages: &[],
        family: Family::Parakeet { graphs: "int8" },
        folder: "parakeet-tdt-0.6b-v3-ultra-int8",
        repo: "Olicorne/parakeet-tdt-0.6b-v3-ultra-onnx",
        revision: "1024c48eabd5238be40858ec784ddd2c67ab0a5a",
        files: &[
            file("config.json", 97, "666903c76b9798caf2c210afd4f6cd60b08a8dbf9800ec8d7a3bc0d2148ac466"),
            file("vocab.txt", 93_939, "d58544679ea4bc6ac563d1f545eb7d474bd6cfa467f0a6e2c1dc1c7d37e3c35d"),
            file("int8/decoder_joint-model.int8.onnx", 18_203_490, "667ffde2242a560923cba6bc7f69ef03d736f8a36ca9588f2e6f9fa818cf2fc1"),
            file("int8/encoder-model.int8.onnx", 649_431_593, "714047d70be4b612dce02e0ab2f9e0d6552f78adc421f408d154070796bc2dcf"),
        ],
    },
    SpeechModel {
        spec: "parakeet:v3",
        title: "Parakeet v3",
        about: "What Ultra was made from. As quick, and wrong a little more often.",
        languages: &[],
        family: Family::Parakeet { graphs: "" },
        folder: "parakeet-tdt-0.6b-v3-int8",
        repo: "istupakov/parakeet-tdt-0.6b-v3-onnx",
        revision: "36f28a2de19134f6ff12d6fe9da639041b92ae7f",
        files: &[
            file("config.json", 131, "7bca5613d27a6afbd685bc7fed04a216e75370c5e62db1d14dbd97bbdc8b29cd"),
            file("vocab.txt", 93_939, "d58544679ea4bc6ac563d1f545eb7d474bd6cfa467f0a6e2c1dc1c7d37e3c35d"),
            file("decoder_joint-model.int8.onnx", 18_202_004, "eea7483ee3d1a30375daedc8ed83e3960c91b098812127a0d99d1c8977667a70"),
            file("encoder-model.int8.onnx", 652_183_999, "6139d2fa7e1b086097b277c7149725edbab89cc7c7ae64b23c741be4055aff09"),
        ],
    },
];

/// Freefall has no such speech model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoSuchModel(String);

impl fmt::Display for NoSuchModel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let specs: Vec<&str> = MODELS.iter().map(|m| m.spec).collect();
        if specs.is_empty() {
            return f.write_str(HOW_TO_GET_ONE);
        }
        write!(
            f,
            "Freefall does not run {}: pick one of {}, or for other languages start whisper.cpp's whisper-server and \
             set stt to whisper-local",
            self.0,
            specs.join(", ")
        )
    }
}

impl std::error::Error for NoSuchModel {}

pub fn find(spec: &str) -> Result<&'static SpeechModel, NoSuchModel> {
    MODELS
        .iter()
        .find(|m| m.spec == spec)
        .ok_or_else(|| NoSuchModel(spec.to_owned()))
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use freefall_kernel::Config;
    use freefall_kernel::egress::speech_is_local;

    use super::*;

    #[test]
    fn every_model_is_pinned() {
        let hex = |s: &str, len| s.len() == len && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        for model in MODELS {
            assert!(hex(model.revision, 40), "{}", model.spec);
            assert!(
                model.files.iter().all(|f| f.bytes > 0 && hex(f.sha256, 64)),
                "{}",
                model.spec
            );
            assert!(
                speech_is_local(model.spec, &Config::default()),
                "{} keeps the voice here",
                model.spec
            );
        }
        assert_eq!(
            MODELS.iter().map(|m| m.folder).collect::<HashSet<_>>().len(),
            MODELS.len()
        );
    }

    #[test]
    fn an_unknown_model_names_the_ones_there_are() {
        assert_eq!(find("parakeet:v3").unwrap().spec, "parakeet:v3");
        for spec in ["whisper:turbo", "canary:180m-flash", "parakeet:v9"] {
            let why = find(spec).unwrap_err().to_string();
            assert!(why.contains(spec) && why.contains("whisper-local"), "{why}");
            assert!(MODELS.iter().all(|m| why.contains(m.spec)), "{why}");
        }
    }
}
