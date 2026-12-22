//! What `open` calls a folder that an app may have the name of: "Music folder", "la carpeta Música".

use crate::kind::named;

/// The word for it in English and in Spanish.
const FOLDER: [&str; 4] = ["folder", "directory", "carpeta", "directorio"];

/// Which one: "music", in small letters without accents. `None`: the name does not say that it is a folder.
pub fn folder_of(name: &str) -> Option<String> {
    named(name, &FOLDER)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_is_named_with_the_word_for_it() {
        for (name, folder) in [
            ("Music folder", "music"),
            ("the Music Folder", "music"),
            ("my downloads directory", "downloads"),
            ("la carpeta Música", "musica"),
            ("Carpeta de descargas", "descargas"),
            ("mi carpeta de Imágenes", "imagenes"),
        ] {
            assert_eq!(folder_of(name).as_deref(), Some(folder), "{name}");
        }
        for name in [
            "Music",
            "folder",
            "la carpeta",
            "Default Folder X",
            "https://example.org/music-folder",
        ] {
            assert_eq!(folder_of(name), None, "{name}");
        }
    }
}
