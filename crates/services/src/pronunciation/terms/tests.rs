use riggy_domain::language::Language;

use super::*;

fn check(language: Language, table: &[(&str, &str)]) {
    let tongue = Tongue::of(language).unwrap();
    let wrong: Vec<String> = table
        .iter()
        .map(|(written, spoken)| (written, spoken, with_terms(written, tongue)))
        .filter(|(_, spoken, result)| result != *spoken)
        .map(|(written, spoken, result)| {
            format!("{written:?}\n  is      {result:?}\n  must be {spoken:?}")
        })
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn english_terms() {
    check(
        Language::English,
        &[
            (
                "v1.0 and Version 2.10",
                "version one point zero and Version two point ten",
            ),
            (
                "version v0.2.0-beta.1",
                "version zero point two point zero beta one",
            ),
            (
                "It runs with Godot 4.7.2.",
                "It runs with Godot four point seven point two.",
            ),
            (
                "I use Python 3.12 now",
                "I use Python three point twelve now",
            ),
            ("Step 4.2 is next", "Step four point two is next"),
            (
                "30 ms, 1 GB, 1.5 GB and 1,260 MB",
                "thirty milliseconds, one gigabyte, one point five gigabytes and one thousand two hundred and sixty megabytes",
            ),
            (
                "10-20 fps at -5 °C",
                "ten to twenty frames per second at minus five degrees Celsius",
            ),
            (
                "88% of 12 km/h",
                "eighty eight percent of twelve kilometres per hour",
            ),
            ("Commit 95d5c1e is pushed", "Commit is pushed"),
            (
                "see src/main.rs and ~/.config/riggy/settings.toml",
                "see main point R S and settings point toml",
            ),
            (
                "a file in /etc/nixos/ or .gitignore",
                "a file in nixos or point gitignore",
            ),
            (
                "github.com has README.md",
                "github point com has README point M D",
            ),
            ("and/or, he said.Then", "and or, he said.Then"),
            ("2x faster, 1x", "two times faster, one time"),
            (
                "1920x1080 in 16:9 at 14:30",
                "one thousand nine hundred and twenty by one thousand eighty in sixteen to nine at 14:30",
            ),
            ("9:16, but at 9:16", "nine to sixteen, but at 9:16"),
            (
                "HTTP 404 in issue #12",
                "HTTP four zero four in issue twelve",
            ),
            ("Part III and I", "Part three and I"),
            (
                "agent_state, Vec::new, --help",
                "agent state, Vec new, help",
            ),
            ("GPT-5, MP3, 4K, H.264", "GPT 5, MP 3, 4 K, H 264"),
            ("the 2nd in the 1990s", "the 2nd in the 1990s"),
            (
                "three commits (95d5c1e, dfe9460 and 1551f2d) done",
                "three commits done",
            ),
            (
                "500x500 px and Rust 1.100 with C#",
                "five hundred by five hundred pixels and Rust one point one hundred with C sharp",
            ),
            ("$20/month, 50 € or $5", "$20 per month, 50 euros or $5"),
            ("Qwen3-TTS", "Qwen 3 TTS"),
            (
                "a -> b, ~5, >= 3 & more, e.g. Ctrl+C",
                "a to b, about 5, at least 3 and more, for example Control C",
            ),
        ],
    );
}

#[test]
fn german_terms() {
    check(
        Language::German,
        &[
            (
                "v1.0 und Version 1.0",
                "Version eins Punkt null und Version eins Punkt null",
            ),
            ("Schritt 4.2.", "Schritt vier Punkt zwei."),
            (
                "Das läuft mit Godot 4.7",
                "Das läuft mit Godot vier Punkt sieben",
            ),
            ("am 24.12.2026", "am 24.12.2026"),
            (
                "30 ms, 1 s, 1 MB und 1.260 MB",
                "dreißig Millisekunden, eine Sekunde, ein Megabyte und eintausend zweihundertsechzig Megabyte",
            ),
            (
                "0,5 h oder 1.5 GB",
                "null Komma fünf Stunden oder eins Punkt fünf Gigabyte",
            ),
            (
                "10–20 % bei -5 °C",
                "zehn bis zwanzig Prozent bei minus fünf Grad Celsius",
            ),
            (
                "3,50 €, 1 €, 100 € und 1.234,00 €",
                "drei Euro fünfzig, ein Euro, einhundert Euro und eintausend zweihundertvierunddreißig Euro",
            ),
            (
                "2x schneller, 1x, 2,2x",
                "zweimal schneller, einmal, zwei Komma zwei mal",
            ),
            (
                "eine 4K-Textur im Kapitel III",
                "eine 4 K-Textur im Kapitel drei",
            ),
            (
                "Fehler 404 in main.rs",
                "Fehler vier null vier in main Punkt R S",
            ),
            (
                "z.B. ca. 3 Dateien & mehr",
                "zum Beispiel circa 3 Dateien und mehr",
            ),
            (
                "20 €/Monat, 1,5 Mio. €, 1 Mio. Zeilen",
                "zwanzig Euro pro Monat, 1,5 Millionen Euro, eine Million Zeilen",
            ),
            (
                "mit 60 fps bei 1.260 Zeilen",
                "mit sechzig FPS bei 1.260 Zeilen",
            ),
            ("fertig.Dann weiter", "fertig.Dann weiter"),
        ],
    );
}
