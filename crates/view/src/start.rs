//! Where the view's process starts: the only place that chooses adapters.

use riggy_domain::messages::Client;
use riggy_domain::ports::{CoreLink, LinkClosed};
use riggy_infrastructure::core_socket::CoreSocket;
use riggy_infrastructure::folders;

pub fn core_link() -> Result<Box<dyn CoreLink>, LinkClosed> {
    CoreSocket::connected(&folders::socket(), Client::View)
        .map(|link| Box::new(link) as Box<dyn CoreLink>)
}
