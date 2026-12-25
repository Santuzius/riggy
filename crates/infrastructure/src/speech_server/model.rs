//! The files of the voice model: Qwen3-TTS in the format of qwentts.cpp, made by its author and under the Apache License 2.0.

use std::path::{Path, PathBuf};

use riggy_domain::settings::{SpeechSettings, VoiceModel};

/// Where the files come from. The revision never changes, so neither do they.
pub(super) const SOURCE: &str = "https://huggingface.co/Serveurperso/Qwen3-TTS-GGUF/resolve/b7ee2e8c7459c3bea99da23e3d178125a7d1713c";

pub(super) struct ModelFile {
    pub name: &'static str,
    pub size: u64,
    pub sha256: &'static str,
}

/// The files of `model`: the one that speaks, then the one that makes sound of it.
pub(super) fn model_files(model: VoiceModel) -> [ModelFile; 2] {
    match model {
        VoiceModel::Large => [
            ModelFile {
                name: "qwen-talker-0.6b-customvoice-Q8_0.gguf",
                size: 968_588_544,
                sha256: "4eb38675c736ed6ac72012846ac8d6ef80e5af8bc05726870f0b3a6569588519",
            },
            ModelFile {
                name: "qwen-tokenizer-12hz-Q8_0.gguf",
                size: 291_150_624,
                sha256: "1883beeed99348fc35e23dd225e9082f93f6f8c109330a33d935baa8acdbfd94",
            },
        ],
        VoiceModel::Small => [
            ModelFile {
                name: "qwen-talker-0.6b-customvoice-Q4_K_M.gguf",
                size: 604_878_080,
                sha256: "b3a7e6613d80f8a703c06267fc1e94d48ce91932ab82ab6e31c50f4ca4868e1e",
            },
            ModelFile {
                name: "qwen-tokenizer-12hz-Q4_K_M.gguf",
                size: 254_974_752,
                sha256: "cf3788b4d50aaa665fb6e57c170396aae03a3555fea52d2b5d0cda902d658039",
            },
        ],
    }
}

/// The folder the user has chosen, or `own`.
pub(super) fn model_folder(settings: &SpeechSettings, own: &Path) -> PathBuf {
    match settings.model_folder.as_str() {
        "" => own.into(),
        // As in a shell, since the user writes it by hand.
        folder => match (folder.strip_prefix("~/"), std::env::home_dir()) {
            (Some(rest), Some(home)) => home.join(rest),
            _ => folder.into(),
        },
    }
}
