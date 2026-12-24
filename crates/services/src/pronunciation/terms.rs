//! Stage 3: technical terms, such as versions, units, file names and identifiers.

use std::sync::LazyLock;

use regex::Regex;

use super::numbers::{amount, cardinal, digits};
use super::replace::{Found, replaced};
use super::tongue::{Tongue, Unit};

/// Endings of files and addresses. Only these make "a.b" a name; otherwise a space may be missing after a sentence.
const ENDINGS: &str = "rs|toml|lock|md|json|yaml|yml|txt|log|py|js|ts|css|html|xml|csv|sql|sh|nix|c|h|cpp|hpp|java|go|rb|lua|gd|tscn|godot|blend|glb|gltf|gguf|png|jpg|jpeg|svg|webp|exr|hdr|gif|wav|mp3|mp4|ogg|pdf|docx|xlsx|pptx|zip|tar|gz|sock|ini|cfg|conf|service|desktop|so|dll|exe|AppImage|com|org|net|io|dev|ai|app|eu|de";
const NUMBER: &str = r"[-−]?\d+(?:[.,]\d+)*";

pub fn with_terms(text: &str, tongue: &Tongue) -> String {
    let mut text = text.to_owned();
    for rule in [
        without_hashes,
        with_paths,
        with_file_names,
        with_signs,
        with_prices_per,
        with_units,
        with_currencies,
        with_versions,
        with_factors,
        with_ratios,
        with_codes,
        with_roman_numerals,
        with_identifiers,
    ] {
        text = rule(&text, tongue);
    }
    text
}

/// A commit's hash tells the listener nothing: "Commit 95d5c1e is pushed" is spoken as "Commit is pushed".
fn without_hashes(text: &str, _: &Tongue) -> String {
    static HASH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r" ?\b[0-9a-f]{7,40}\b").unwrap());
    static LEFT_OVER: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r" ?\((?:,|and|und|\s)*\)").unwrap());
    let shorter = replaced(text, &HASH, |found| {
        let hash = found.group(0);
        let mixed = hash.contains(|c: char| c.is_ascii_digit())
            && hash.contains(|c: char| c.is_ascii_alphabetic());
        mixed.then(String::new)
    });
    if shorter == text {
        return shorter;
    }
    // Brackets that held nothing else.
    LEFT_OVER.replace_all(&shorter, "").into()
}

/// Of a path only the last part.
fn with_paths(text: &str, _: &Tongue) -> String {
    static PATH: LazyLock<Regex> = LazyLock::new(|| {
        let name = r"[\w.\-]+";
        Regex::new(&format!(
            r"(?:(?:~|\.{{1,2}})?/(?:{name}/)*|(?:{name}/)+)({name})?"
        ))
        .unwrap()
    });
    static ENDS_IN_A_FILE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(&format!(r"\.(?:{ENDINGS})\.?$")).unwrap());
    replaced(text, &PATH, |found| {
        if !found.before.is_empty() && !found.before.ends_with([' ', '(', '"', '„', '“']) {
            return None;
        }
        let path = found.group(0);
        let last = found.group(1);
        let absolute = path.starts_with(['~', '/', '.']) && path.len() > 1;
        if last.is_empty() {
            return absolute.then(|| {
                path.trim_end_matches('/')
                    .rsplit('/')
                    .next()
                    .unwrap_or_default()
                    .into()
            });
        }
        (absolute || ENDS_IN_A_FILE.is_match(last)).then(|| last.into())
    })
}

/// "main.rs" is spoken as "main point R S", ".gitignore" as "point gitignore".
fn with_file_names(text: &str, tongue: &Tongue) -> String {
    static NAME: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(&format!(r"([\w\-]*[\w\-](?:\.[\w\-]+)*)\.({ENDINGS})\b")).unwrap()
    });
    static HIDDEN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\.([a-z][\w\-]+)").unwrap());
    let text = replaced(text, &NAME, |found| {
        let stem = found.group(1);
        let is_name = stem.chars().filter(|c| c.is_alphabetic()).count() > 1
            && !found.after.starts_with(|c: char| c.is_alphanumeric());
        let ending = spoken_ending(found.group(2));
        let stem = stem.replace('.', &format!(" {} ", tongue.point));
        is_name.then(|| format!("{stem} {} {ending}", tongue.point))
    });
    replaced(&text, &HIDDEN, |found| {
        let is_name = found.before.is_empty() || found.before.ends_with([' ', '(', '"']);
        is_name.then(|| format!("{} {}", tongue.point, found.group(1)))
    })
}

/// Short endings and those without a vowel are spelled, the others are read as words.
fn spoken_ending(ending: &str) -> String {
    let word = ending.len() > 2 && ending.contains(['a', 'e', 'i', 'o', 'u', 'A']);
    if word {
        return ending.into();
    }
    let letters: Vec<String> = ending.to_uppercase().chars().map(String::from).collect();
    letters.join(" ")
}

fn with_signs(text: &str, tongue: &Tongue) -> String {
    let mut text = text.to_owned();
    for (sign, words) in tongue.signs {
        // Cheap, because hardly any text contains one.
        if text.contains(sign) {
            let pattern = Regex::new(&regex::escape(sign)).unwrap();
            let word = sign.starts_with(char::is_alphanumeric);
            text = replaced(&text, &pattern, |found| {
                if word {
                    return found.stands_alone().then(|| (*words).into());
                }
                // A sign of its own between two numbers belongs to them, as in "3 × 4 px".
                Some(format!(" {words} "))
            });
        }
    }
    text
}

/// "20 €/Monat" is "20 € pro Monat".
fn with_prices_per(text: &str, tongue: &Tongue) -> String {
    static PER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"([\d€$])/(\p{L})").unwrap());
    PER.replace_all(text, format!("$1 {} $2", tongue.per))
        .into()
}

/// Signs of currencies that no number stands right behind: "1,5 Millionen €", but not "$5", which the library knows.
fn with_currencies(text: &str, tongue: &Tongue) -> String {
    let mut text = text.to_owned();
    for (sign, words) in tongue.currencies {
        if text.contains(sign) {
            let pattern = Regex::new(&regex::escape(sign)).unwrap();
            text = replaced(&text, &pattern, |found| {
                (!found.after.starts_with(|c: char| c.is_ascii_digit()))
                    .then(|| format!(" {words}"))
            });
        }
    }
    text
}

/// "30 ms", "1.260 MB" and "10-20 °C".
fn with_units(text: &str, tongue: &Tongue) -> String {
    static NUMBERS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(&format!(r"({NUMBER})(?:\s?[-–]\s?(\d+(?:[.,]\d+)*))?[\s\u{{A0}}\u{{202F}}]?([\p{{L}}°%€$][\p{{L}}/]*)")).unwrap()
    });
    replaced(text, &NUMBERS, |found| {
        let unit = tongue
            .units
            .iter()
            .find(|unit| unit.written == found.group(3))?;
        if !found.stands_alone() {
            return None;
        }
        let (from, to) = (found.group(1), found.group(2));
        // "the 1990s"
        if found.group(0).ends_with("0s") && from.len() == 4 {
            return None;
        }
        Some(if to.is_empty() {
            quantity(from, unit, tongue)
        } else {
            format!(
                "{} {} {}",
                amount(from, tongue),
                tongue.to,
                quantity(to, unit, tongue)
            )
        })
    })
}

fn quantity(number: &str, unit: &Unit, tongue: &Tongue) -> String {
    if number == "1" {
        return unit.one.into();
    }
    // Prices: "3,50 €" is "drei Euro fünfzig".
    if unit.written == "€" || unit.written == "$" {
        let decimals = number.rsplit(',').next().unwrap_or_default();
        if number.contains(',') && decimals.len() == 2 {
            let whole = &number[..number.len() - 3];
            let whole = if whole == "1" {
                unit.one.into()
            } else {
                format!("{} {}", amount(whole, tongue), unit.many)
            };
            return match decimals {
                "00" => whole,
                _ => format!("{whole} {}", cardinal(decimals, tongue)),
            };
        }
    }
    format!("{} {}", amount(number, tongue), unit.many)
}

/// "v1.0", "4.7.2" and "Step 4.2": every part is a number of its own.
fn with_versions(text: &str, tongue: &Tongue) -> String {
    static VERSION: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"([vV])?(\d+(?:\.\d+)*)(?:-?(alpha|beta|rc)[.\-]?(\d*))?").unwrap()
    });
    replaced(text, &VERSION, |found| {
        let written = found.group(2);
        let parts: Vec<&str> = written.split('.').collect();
        let marked = !found.group(1).is_empty();
        let before = found.word_before();
        let announced = tongue.numbered.contains(&before.as_str());
        let named = parts.len() > 1 && !found.starts_a_sentence() && is_name(found.before);
        let is_version = marked
            || !found.group(3).is_empty()
            || (parts.len() > 2 && !is_date(&parts))
            || (parts.len() > 1 && announced)
            // Three digits may also be thousands in German.
            || (named && (parts[1].len() != 3 || tongue.decimal == tongue.point));
        if !is_version || !found.stands_alone() {
            return None;
        }
        let numbers: Vec<String> = parts.iter().map(|part| cardinal(part, tongue)).collect();
        let mut spoken = numbers.join(&format!(" {} ", tongue.point));
        if marked && before != tongue.version.to_lowercase() {
            spoken = format!("{} {spoken}", tongue.version);
        }
        match found.group(3) {
            "" => {}
            "rc" => spoken += " R C",
            stage => spoken += &format!(" {stage}"),
        }
        if !found.group(4).is_empty() {
            spoken += &format!(" {}", cardinal(found.group(4), tongue));
        }
        Some(spoken)
    })
}

/// Whether the word before is a name, such as "Godot" in "with Godot 4.7": it starts with a capital letter without starting the sentence.
fn is_name(before: &str) -> bool {
    let trimmed = before.trim_end();
    let word = trimmed.split_whitespace().last().unwrap_or_default();
    let rest = trimmed[..trimmed.len() - word.len()].trim_end();
    before.ends_with(' ')
        && word.starts_with(char::is_uppercase)
        && word.ends_with(char::is_alphabetic)
        && !rest.is_empty()
        && !rest.ends_with(['.', '!', '?', ':'])
}

/// Day, month and year of a German date.
fn is_date(parts: &[&str]) -> bool {
    let number = |part: &str| part.parse::<u32>().unwrap_or(0);
    matches!(parts, [day, month, year] if (1..=31).contains(&number(day)) && (1..=12).contains(&number(month)) && year.len() == 4)
}

/// "2x" is "two times" or "zweimal".
fn with_factors(text: &str, tongue: &Tongue) -> String {
    static FACTOR: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(&format!(r"({NUMBER})[x×]")).unwrap());
    replaced(text, &FACTOR, |found| {
        if !found.stands_alone() {
            return None;
        }
        let number = found.group(1);
        Some(match (tongue.by, number) {
            ("mal", "1") => "einmal".into(),
            ("mal", _) if number.chars().all(|c| c.is_ascii_digit()) => {
                format!("{}mal", cardinal(number, tongue))
            }
            ("mal", _) => format!("{} mal", amount(number, tongue)),
            (_, "1") => "one time".into(),
            _ => format!("{} times", amount(number, tongue)),
        })
    })
}

/// "1920x1080" and "16:9". Other pairs with a colon are times of day.
fn with_ratios(text: &str, tongue: &Tongue) -> String {
    static SIDES: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(\d+)(?:\s?([x×])\s?|(:))(\d+)(\s?px)?").unwrap());
    replaced(text, &SIDES, |found| {
        let (left, right) = (found.group(1), found.group(4));
        let rectangle = !found.group(2).is_empty();
        let time = right.len() == 2 && (left, right) != ("9", "16");
        let clock = ["um", "at", "ab", "bis", "gegen"].contains(&found.word_before().as_str())
            || ["Uhr", "am", "pm"].contains(&found.word_after());
        if !found.stands_alone() || !rectangle && (time || clock) {
            return None;
        }
        let between = if rectangle { tongue.by } else { tongue.ratio };
        let pixels = if found.group(5).is_empty() {
            ""
        } else {
            " pixels"
        };
        let pixels = if tongue.by == "mal" {
            pixels.replace("pixels", "Pixel")
        } else {
            pixels.into()
        };
        Some(format!(
            "{} {between} {}{pixels}",
            cardinal(left, tongue),
            cardinal(right, tongue)
        ))
    })
}

/// "HTTP 404" is read digit by digit, "#12" as a number.
fn with_codes(text: &str, tongue: &Tongue) -> String {
    static CODE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(#)?(\d+)").unwrap());
    replaced(text, &CODE, |found| {
        let number = found.group(2);
        if !found.group(1).is_empty() {
            return found.stands_alone().then(|| cardinal(number, tongue));
        }
        let code = number.len() == 3 && tongue.codes.contains(&found.word_before().as_str());
        (code && found.stands_alone()).then(|| digits(number, tongue))
    })
}

/// "Kapitel III", but no single "I", which is also a word.
fn with_roman_numerals(text: &str, tongue: &Tongue) -> String {
    const NUMERALS: [&str; 20] = [
        "I", "II", "III", "IV", "V", "VI", "VII", "VIII", "IX", "X", "XI", "XII", "XIII", "XIV",
        "XV", "XVI", "XVII", "XVIII", "XIX", "XX",
    ];
    static NUMERAL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[IVX]+").unwrap());
    replaced(text, &NUMERAL, |found| {
        let numeral = found.group(0);
        let announced = tongue.numbered.contains(&found.word_before().as_str());
        if !announced || !found.stands_alone() || numeral == "I" {
            return None;
        }
        let value = NUMERALS.iter().position(|known| *known == numeral)? + 1;
        Some(cardinal(&value.to_string(), tongue))
    })
}

/// Names from code: "agent_state" becomes two words, "MP3" and "GPT-5" get a pause before the number.
fn with_identifiers(text: &str, tongue: &Tongue) -> String {
    static OPTION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"--?([A-Za-z])").unwrap());
    static CAPITAL_DIGIT: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\b(\p{Lu})\.(\d)").unwrap());
    static LETTER_DIGIT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(\p{L})-?(\d)").unwrap());
    static DIGIT_LETTER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(\d)(\p{L})").unwrap());
    static DIGIT_WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(\d)-(\p{L})").unwrap());
    static PLUS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\+\s?(\d)").unwrap());
    let text = replaced(text, &OPTION, |found: &Found| {
        let option = found.before.is_empty() || found.before.ends_with([' ', '(', '"']);
        option.then(|| found.group(1).into())
    });
    let text = text.replace("::", " ").replace('_', " ");
    let text = CAPITAL_DIGIT.replace_all(&text, "$1 $2");
    let text = LETTER_DIGIT.replace_all(&text, "$1 $2");
    let ordinals_stay = |found: &Found| {
        let rest = format!("{}{}", found.group(2), found.after);
        let ordinal = ["st", "nd", "rd", "th", "s"].iter().any(|ending| {
            rest.strip_prefix(ending)
                .is_some_and(|rest| !rest.starts_with(char::is_alphanumeric))
        });
        (!ordinal || tongue.decimal != "point")
            .then(|| format!("{} {}", found.group(1), found.group(2)))
    };
    let text = replaced(&text, &DIGIT_LETTER, ordinals_stay);
    let text = DIGIT_WORD.replace_all(&text, "$1 $2");
    let text = PLUS.replace_all(&text, format!(" {} $1", tongue.plus));
    // "and/or" and "Ctrl+C": the sign itself is not spoken.
    let text = replaced(&text, &SEPARATOR, |found| {
        let between_letters = found.before.ends_with(char::is_alphabetic)
            && found.after.starts_with(char::is_alphabetic);
        between_letters.then(|| " ".into())
    });
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

static SEPARATOR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[/+]").unwrap());

#[cfg(test)]
mod tests {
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
}
