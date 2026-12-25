//! What a target has to provide.

use std::time::Duration;

use paseo_client::address::Address;
use paseo_client::connection::SocketId;
use paseo_client::frames::Frame;
use paseo_client::hello::Password;
use tokio::sync::mpsc::UnboundedSender;

/// Opens WebSockets, and wakes the client up.
pub(crate) trait Network {
    type Socket: Socket;

    /// Starts to open one. How that goes comes as reports.
    fn open(
        &self,
        address: &Address,
        password: Option<&Password>,
        reports: Reports,
    ) -> Self::Socket;
    fn sleep(&self, time: Duration) -> impl Future<Output = ()>;
}

/// One WebSocket. Dropping it drops the connection.
pub(crate) trait Socket {
    /// Sends after all earlier frames. Does nothing if it is not open.
    fn send(&mut self, frame: Frame);
    /// How many bytes it has not sent yet.
    fn waiting(&self) -> usize;
    fn close(self, code: u16, reason: &str);
}

#[derive(Debug)]
pub(crate) enum Report {
    Opened,
    Received(Frame),
    /// Browsers keep the reason to themselves.
    Failed(Option<String>),
    Closed {
        code: Option<u16>,
        reason: String,
    },
}

/// Where a socket reports to. Nobody may listen any more.
#[derive(Clone)]
pub(crate) struct Reports {
    pub socket: SocketId,
    pub to: UnboundedSender<(SocketId, Report)>,
}

impl Reports {
    pub fn send(&self, report: Report) {
        let _ = self.to.send((self.socket, report));
    }
}

/// The subprotocol that carries a password, for browsers, which cannot send headers.
pub(crate) fn subprotocol(password: Option<&Password>) -> Option<String> {
    let password = password?.as_bearer()?;
    Some(format!("paseo.bearer.{password}"))
}

/// Browsers only let a page send some codes, and Paseo sends the same ones everywhere.
pub(crate) fn code_to_send(code: u16) -> u16 {
    if code == 1000 || (3000..=4999).contains(&code) {
        code
    } else {
        1000
    }
}
