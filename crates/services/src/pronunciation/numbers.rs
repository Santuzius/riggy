//! Stage 4: numbers, dates, times and amounts. [text-processing-rs](https://github.com/FluidInference/text-processing-rs) knows most of them. The rules here come first and catch what it reads wrong or not at all.

use std::sync::LazyLock;

use regex::Regex;
use riggy_domain::language::Language;
use text_processing_rs::{tn_normalize_lang, tn_normalize_sentence_lang};

use super::replace::{Found, replaced};
use super::tongue::Tongue;

pub fn with_numbers(text: &str, tongue: &Tongue) -> String {
    if !text.contains(|c: char| c.is_ascii_digit()) {
        return text.into();
    }
    let mut text = text.to_owned();
    let german = tongue.language == Language::German;
    text = with_iso_dates(&text, tongue);
    if german {
        text = with_days_and_months(&text);
    }
    text = with_phone_numbers(&text, tongue);
    text = with_fractions(&text, tongue);
    text = with_ranges(&text, tongue);
    if german {
        text = with_german_sentence_ends(&text, tongue);
        text = with_german_ordinals(&text, tongue);
        text = with_german_years(&text, tongue);
        text = with_german_ones(&text);
    }
    text = with_amounts(&text, tongue);
    let spoken = tn_normalize_sentence_lang(&text, tongue.language.code());
    // The library takes the full stop after a last "3." for part of the number.
    if text.ends_with('.') && !spoken.ends_with('.') {
        spoken + "."
    } else {
        spoken
    }
}

/// A whole number without separators in words.
pub fn cardinal(number: &str, tongue: &Tongue) -> String {
    let short = number.trim_start_matches('0');
    let number = if short.is_empty() { "0" } else { short };
    if number.len() > 12 {
        return digits(number, tongue);
    }
    let code = tongue.language.code();
    match tongue.language {
        // Without separators the library reads long numbers like years or digit by digit.
        Language::English if number.len() > 3 => {
            let groups: Vec<&str> = (0..number.len())
                .rev()
                .step_by(3)
                .map(|end| &number[end.saturating_sub(2)..=end])
                .collect();
            let groups: Vec<&str> = groups.into_iter().rev().collect();
            tn_normalize_lang(&groups.join(","), code)
        }
        _ => tn_normalize_lang(number, code),
    }
}

/// Every digit as a word of its own.
pub fn digits(number: &str, tongue: &Tongue) -> String {
    let words: Vec<String> = number
        .chars()
        .filter(char::is_ascii_digit)
        .map(|digit| tn_normalize_lang(&digit.to_string(), tongue.language.code()))
        .collect();
    words.join(" ")
}

/// A number as it is written in this language, with sign, separators and decimals, in words.
pub fn amount(written: &str, tongue: &Tongue) -> String {
    let (sign, number) = match written.strip_prefix(['-', '−']) {
        Some(number) => (format!("{} ", tongue.minus), number),
        None => (String::new(), written),
    };
    let (thousands, decimal) = if tongue.language == Language::German {
        ('.', ',')
    } else {
        (',', '.')
    };
    let (whole, decimals) = match number.split_once(decimal) {
        Some((whole, decimals)) => (whole, Some((decimals, tongue.decimal))),
        // The other separator, if it does not divide groups of three.
        None => match number.split_once(thousands) {
            Some((whole, decimals))
                if !number
                    .split(thousands)
                    .skip(1)
                    .all(|group| group.len() == 3) =>
            {
                (
                    whole,
                    Some((
                        decimals,
                        if thousands == '.' {
                            tongue.point
                        } else {
                            tongue.decimal
                        },
                    )),
                )
            }
            _ => (number, None),
        },
    };
    let whole = cardinal(&whole.replace(thousands, ""), tongue);
    match decimals {
        Some((decimals, separator)) => {
            format!("{sign}{whole} {separator} {}", digits(decimals, tongue))
        }
        None => format!("{sign}{whole}"),
    }
}

/// "2026-12-24" in the form the library knows.
fn with_iso_dates(text: &str, tongue: &Tongue) -> String {
    static DATE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(\d{4})-(\d{2})-(\d{2})").unwrap());
    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    replaced(text, &DATE, |found| {
        let (year, month, day) = (
            found.group(1),
            found.group(2),
            found.group(3).trim_start_matches('0'),
        );
        let name = MONTHS.get(month.parse::<usize>().ok()?.checked_sub(1)?)?;
        if !found.stands_alone() {
            return None;
        }
        Some(if tongue.language == Language::German {
            format!("{day}.{}.{year}", month.trim_start_matches('0'))
        } else {
            format!("{name} {day}, {year}")
        })
    })
}

const GERMAN_MONTHS: [&str; 12] = [
    "Januar",
    "Februar",
    "März",
    "April",
    "Mai",
    "Juni",
    "Juli",
    "August",
    "September",
    "Oktober",
    "November",
    "Dezember",
];

/// "am 24.12." with the name of the month.
fn with_days_and_months(text: &str) -> String {
    static DATE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(\d{1,2})\.(\d{1,2})\.").unwrap());
    replaced(text, &DATE, |found| {
        let name = GERMAN_MONTHS.get(found.group(2).parse::<usize>().ok()?.checked_sub(1)?)?;
        let announced = ["am", "vom", "zum", "bis", "seit", "ab", "der", "den", "dem"]
            .contains(&found.word_before().as_str());
        let end = if found.after.trim().is_empty() {
            "."
        } else {
            ""
        };
        (announced && found.stands_alone()).then(|| format!("{}. {name}{end}", found.group(1)))
    })
}

fn with_phone_numbers(text: &str, tongue: &Tongue) -> String {
    static PHONE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?:\+|\b00?)\d[\d /\-]{6,}\d\b").unwrap());
    replaced(text, &PHONE, |found| Some(digits(found.group(0), tongue)))
}

/// Simple fractions; other pairs are a part and its whole: "7/10" is "seven of ten".
fn with_fractions(text: &str, tongue: &Tongue) -> String {
    static FRACTION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(\d+)\s?/\s?(\d+)").unwrap());
    replaced(text, &FRACTION, |found| {
        if !found.stands_alone() {
            return None;
        }
        let german = tongue.language == Language::German;
        Some(match (found.group(1), found.group(2)) {
            ("1", "2") => if german { "ein halb" } else { "one half" }.into(),
            ("1", "3") => if german { "ein Drittel" } else { "one third" }.into(),
            ("2", "3") => if german { "zwei Drittel" } else { "two thirds" }.into(),
            ("1", "4") => if german { "ein Viertel" } else { "one quarter" }.into(),
            ("3", "4") => if german {
                "drei Viertel"
            } else {
                "three quarters"
            }
            .into(),
            (part, whole) => format!(
                "{} {} {}",
                cardinal(part, tongue),
                tongue.of,
                cardinal(whole, tongue)
            ),
        })
    })
}

/// "10-20" and "2024–2026".
fn with_ranges(text: &str, tongue: &Tongue) -> String {
    static RANGE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(\d+(?:[.,]\d+)?)\s?[-–]\s?(\d+(?:[.,]\d+)?)").unwrap());
    replaced(text, &RANGE, |found| {
        found
            .stands_alone()
            .then(|| format!("{} {} {}", found.group(1), tongue.to, found.group(2)))
    })
}

/// "Das sind 3. Dann …" ends a sentence, "Die 3. Stufe" counts.
fn with_german_sentence_ends(text: &str, tongue: &Tongue) -> String {
    static NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(\d+)\.").unwrap());
    const COUNTING: [&str; 30] = [
        "der", "die", "das", "dem", "den", "des", "am", "im", "zum", "zur", "vom", "beim", "ein",
        "eine", "einen", "einem", "einer", "jede", "jeder", "jedes", "jeden", "diese", "dieser",
        "dieses", "diesem", "diesen", "ab", "bis", "seit", "und",
    ];
    replaced(text, &NUMBER, |found| {
        let next = found.word_after();
        let counts = found.starts_a_sentence() && !next.is_empty()
            || COUNTING.contains(&found.word_before().as_str())
            || GERMAN_MONTHS.iter().any(|month| next.starts_with(month));
        let ends = found.after.trim().is_empty() || next.starts_with(char::is_uppercase);
        (ends && !counts && found.stands_alone())
            .then(|| format!("{}.", german_number(found, tongue)))
    })
}

/// "im 2. Versuch" is "im zweiten Versuch", where the library only knows "zweite".
fn with_german_ordinals(text: &str, tongue: &Tongue) -> String {
    static ORDINAL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(\d+)\.").unwrap());
    const BENT: [&str; 18] = [
        "im", "am", "zum", "zur", "beim", "vom", "dem", "den", "des", "einem", "einen", "einer",
        "jedem", "jeden", "diesem", "diesen", "ab", "seit",
    ];
    const BENDING: [&str; 10] = [
        "in", "mit", "von", "bei", "aus", "zu", "nach", "seit", "auf", "vor",
    ];
    replaced(text, &ORDINAL, |found| {
        let article = found.word_before();
        // "in der 3. Stufe", but "der 3. Lauf".
        let preposition = found
            .before
            .split_whitespace()
            .rev()
            .nth(1)
            .unwrap_or_default()
            .to_lowercase();
        let bent = BENT.contains(&article.as_str())
            || article == "der" && BENDING.contains(&preposition.as_str());
        let next = found.word_after();
        if !bent
            || !found.stands_alone()
            || next.is_empty()
            || GERMAN_MONTHS.iter().any(|month| next.starts_with(month))
        {
            return None;
        }
        let ordinal = tn_normalize_lang(&format!("{}.", found.group(1)), tongue.language.code());
        ordinal.ends_with("te").then(|| ordinal + "n")
    })
}

/// "seit 1998" is "neunzehnhundertachtundneunzig"; before a noun, as in "1500 Zeilen", it is a plain number.
fn with_german_years(text: &str, tongue: &Tongue) -> String {
    static YEAR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"1[1-9]\d\d").unwrap());
    replaced(text, &YEAR, |found| {
        // A date gets its year from the library, which would not know the day without it.
        let year = found.stands_alone() && !found.before.ends_with('.');
        year.then(|| german_number(found, tongue))
    })
}

fn german_number(found: &Found, tongue: &Tongue) -> String {
    let number = found.group(0).trim_end_matches('.');
    let plain =
        found.word_after().starts_with(char::is_uppercase) && !found.group(0).ends_with('.');
    if number.len() == 4 && ("1100".."2000").contains(&number) && !plain {
        let rest = if &number[2..] == "00" {
            String::new()
        } else {
            cardinal(&number[2..], tongue)
        };
        return format!("{}hundert{rest}", cardinal(&number[..2], tongue));
    }
    cardinal(number, tongue)
}

/// "1 Fehler" is "ein Fehler", "1 Datei" is "eine Datei".
fn with_german_ones(text: &str) -> String {
    static ONE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"1").unwrap());
    replaced(text, &ONE, |found| {
        let next = found
            .word_after()
            .trim_end_matches(|c: char| !c.is_alphanumeric());
        if !found.stands_alone() || next.is_empty() {
            return None;
        }
        if next == "Uhr" {
            return Some("ein".into());
        }
        if next.starts_with(char::is_uppercase) {
            return Some(if is_feminine(next) { "eine" } else { "ein" }.into());
        }
        // An adjective shows the gender with its ending; other small words mean the number itself.
        match next {
            _ if next.ends_with("er") || next.ends_with("es") => Some("ein".into()),
            _ if next.ends_with('e') => Some("eine".into()),
            _ => None,
        }
    })
}

/// A guess from the ending, right for most nouns in reports about software.
fn is_feminine(noun: &str) -> bool {
    const ENDINGS: [&str; 22] = [
        "ung", "heit", "keit", "schaft", "ion", "tät", "ei", "ik", "ur", "enz", "anz", "e", "zahl",
        "zeit", "arbeit", "antwort", "nacht", "stadt", "app", "mail", "art", "taste",
    ];
    const OTHERS: [&str; 18] = [
        "ende",
        "name",
        "auge",
        "gebäude",
        "release",
        "feature",
        "interface",
        "image",
        "package",
        "issue",
        "update",
        "template",
        "file",
        "node",
        "theme",
        "code",
        "frame",
        "ei",
    ];
    let noun = noun.to_lowercase();
    ENDINGS.iter().any(|ending| noun.ends_with(ending))
        && !OTHERS
            .iter()
            .any(|other| noun.ends_with(other) && (*other != "ei" || noun == "ei"))
}

/// Numbers with a sign, separators or decimals, and long ones, which the library reads digit by digit.
fn with_amounts(text: &str, tongue: &Tongue) -> String {
    static NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[-−]?\d+(?:[.,]\d+)*").unwrap());
    replaced(text, &NUMBER, |found| {
        let number = found.group(0);
        let plain = number.chars().all(|c| c.is_ascii_digit());
        let price = found.before.ends_with(['$', '€', '£']);
        let date = tongue.language == Language::German
            && number.split('.').count() == 3
            && number
                .rsplit('.')
                .next()
                .is_some_and(|year| year.len() == 4);
        if price
            || date
            || !found.stands_alone()
            || plain && (number.len() < 5 && !number.starts_with('0') || number == "0")
        {
            return None;
        }
        if plain && number.starts_with('0') {
            return Some(digits(number, tongue));
        }
        Some(amount(number, tongue))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(language: Language, table: &[(&str, &str)]) {
        let tongue = Tongue::of(language).unwrap();
        let wrong: Vec<String> = table
            .iter()
            .map(|(written, spoken)| (written, spoken, with_numbers(written, tongue)))
            .filter(|(_, spoken, result)| result != *spoken)
            .map(|(written, spoken, result)| {
                format!("{written:?}\n  is      {result:?}\n  must be {spoken:?}")
            })
            .collect();
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    #[test]
    fn english_numbers() {
        check(
            Language::English,
            &[
                (
                    "22 of 25 tests pass.",
                    "twenty two of twenty five tests pass.",
                ),
                (
                    "7/10 is more than 1/2",
                    "seven of ten is more than one half",
                ),
                ("10-20 minutes", "ten to twenty minutes"),
                (
                    "1,260 files, 12345 lines",
                    "one thousand two hundred and sixty files, twelve thousand three hundred and forty five lines",
                ),
                (
                    "on 2026-12-24 at 2:30 pm",
                    "on december twenty fourth, twenty twenty six at two thirty PM",
                ),
                (
                    "since 1998, the 2nd time",
                    "since nineteen ninety eight, the second time",
                ),
                ("3.14 and -5", "three point one four and minus five"),
                ("$3.50 or $5", "three dollars fifty cents or five dollars"),
                (
                    "call +49 170 1234567",
                    "call four nine one seven zero one two three four five six seven",
                ),
                ("agent 007", "agent zero zero seven"),
                ("No number here.", "No number here."),
            ],
        );
    }

    #[test]
    fn german_numbers() {
        check(
            Language::German,
            &[
                (
                    "22 von 25 Tests laufen.",
                    "zweiundzwanzig von fünfundzwanzig Tests laufen.",
                ),
                ("1/2 davon, 11/11 grün", "ein halb davon, elf von elf grün"),
                ("10-20 Minuten", "zehn bis zwanzig Minuten"),
                (
                    "1.234.567 Zeilen",
                    "eine million zweihundertvierunddreißigtausend fünfhundertsiebenundsechzig Zeilen",
                ),
                (
                    "1 Fehler, 1 Datei, 1 neue Version, 1 von 3",
                    "ein Fehler, eine Datei, eine neue Version, eins von drei",
                ),
                (
                    "seit 1998, 1500 Zeilen, 2026",
                    "seit neunzehnhundertachtundneunzig, eintausend fünfhundert Zeilen, zweitausendsechsundzwanzig",
                ),
                (
                    "Die 2. Stufe. Es sind 3. Dann kommt die 4.",
                    "Die zweite Stufe. Es sind drei. Dann kommt die vierte.",
                ),
                (
                    "im 2. Versuch, in der 3. Stufe, der 3. Lauf",
                    "im zweiten Versuch, in der dritten Stufe, der dritte Lauf",
                ),
                ("2. Stufe fertig", "zweite Stufe fertig"),
                (
                    "am 24.12. und am 3.1.2027",
                    "am vierundzwanzigsten dezember und am dritten januar zweitausendsiebenundzwanzig",
                ),
                (
                    "am 2026-12-24 um 14:30 Uhr",
                    "am vierundzwanzigsten dezember zweitausendsechsundzwanzig um vierzehn uhr dreißig",
                ),
                (
                    "am 24. Dezember um 1 Uhr",
                    "am vierundzwanzigsten dezember um ein Uhr",
                ),
                ("0,5 und -5", "null Komma fünf und minus fünf"),
            ],
        );
    }
}
