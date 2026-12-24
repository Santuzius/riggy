//! The graphics cards of this computer.

use std::path::PathBuf;

use riggy_domain::settings::GraphicsCard;

/// Where the Vulkan drivers describe themselves.
const FOLDERS: [&str; 3] = [
    "/run/opengl-driver/share/vulkan/icd.d",
    "/etc/vulkan/icd.d",
    "/usr/share/vulkan/icd.d",
];

/// The makers' numbers on the PCI bus and how the files of their drivers begin, the maker of the strongest cards first.
const MAKERS: [(&str, &str); 3] = [
    ("0x10de", "nvidia_icd"),
    ("0x1002", "radeon_icd"),
    ("0x8086", "intel_icd"),
];

/// The Vulkan driver of this card, for `VK_DRIVER_FILES`: programs take the first card they are offered, which is often the wrong one. None leaves the choice to the system, as with cards of one maker only.
pub fn driver(card: GraphicsCard) -> Option<PathBuf> {
    if std::env::var_os("VK_DRIVER_FILES").is_some() {
        return None;
    }
    let cards = std::fs::read_dir("/sys/class/drm").ok()?;
    let makers: Vec<String> = cards
        .flatten()
        .filter_map(|card| std::fs::read_to_string(card.path().join("device/vendor")).ok())
        .map(|maker| maker.trim().to_owned())
        .collect();
    let name = driver_name(card, &makers)?;
    let files = FOLDERS
        .iter()
        .filter_map(|folder| std::fs::read_dir(folder).ok())
        .flatten()
        .flatten();
    files.map(|file| file.path()).find(|file| {
        file.file_name()
            .is_some_and(|file| file.to_string_lossy().starts_with(name))
    })
}

fn driver_name(card: GraphicsCard, makers: &[String]) -> Option<&'static str> {
    let mut present = MAKERS
        .into_iter()
        .filter(|(number, _)| makers.iter().any(|maker| maker == number))
        .map(|(_, driver)| driver);
    let strongest = present.next()?;
    let weakest = present.next_back()?;
    Some(match card {
        GraphicsCard::Strongest => strongest,
        GraphicsCard::PowerSaving => weakest,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_driver_is_chosen_only_between_makers() {
        let name = |card, makers: &[&str]| {
            let makers: Vec<String> = makers.iter().map(|&maker| maker.into()).collect();
            driver_name(card, &makers)
        };
        let laptop = ["0x8086", "0x10de"];
        assert_eq!(name(GraphicsCard::Strongest, &laptop), Some("nvidia_icd"));
        assert_eq!(name(GraphicsCard::PowerSaving, &laptop), Some("intel_icd"));
        assert_eq!(name(GraphicsCard::PowerSaving, &["0x8086"]), None);
        assert_eq!(name(GraphicsCard::Strongest, &[]), None);
    }
}
