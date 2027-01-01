//! Reading web pages: what a browser has found becomes a text for agents, which is kept for a while.

mod choice;
mod links;
mod menus;
mod own_version;
mod page;
mod parts;
mod reader;

pub use page::{Page, is_check_title};
pub use reader::{MOST_PAGES, Part, Reader, Wanted};
