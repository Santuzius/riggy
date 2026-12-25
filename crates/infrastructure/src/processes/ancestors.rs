//! Which programs started this one.

/// Chains this long do not happen; it only keeps a broken `/proc` from holding Riggy up.
const LONGEST: usize = 64;

/// The process numbers of the programs that started this one, its parent first, without the first program of the system.
pub fn ancestors() -> Vec<u32> {
    std::iter::successors(parent(std::process::id()), |&program| parent(program))
        .take_while(|&program| program > 1)
        .take(LONGEST)
        .collect()
}

fn parent(program: u32) -> Option<u32> {
    let stat = std::fs::read_to_string(format!("/proc/{program}/stat")).ok()?;
    parent_in(&stat)
}

/// The parent is the second field after the name, which stands in brackets and may hold anything, also brackets.
fn parent_in(stat: &str) -> Option<u32> {
    let (_, fields) = stat.rsplit_once(')')?;
    fields.split_whitespace().nth(1)?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_parent_comes_first() {
        assert_eq!(ancestors()[0], std::os::unix::process::parent_id());
        assert_eq!(parent_in("12 (odd) name) S 7 12 12 0"), Some(7));
    }
}
