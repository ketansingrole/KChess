pub mod chat;
pub mod connection;
pub(crate) mod events;
pub mod facts;
pub mod model;
pub mod server;
pub mod shared;

use connection::OnlineConnection;
use model::{Ctx, Model, Run};
use server::ServerEvent;

impl Model {
    pub fn event(&mut self, event: &ServerEvent, ctx: &Ctx) {
        Run::new(self, ctx).read_event(event);
    }

    pub fn connection(&mut self, report: &OnlineConnection, ctx: &Ctx) {
        Run::new(self, ctx).read_connection(report);
    }

    pub fn checking(&mut self, ctx: &Ctx) {
        self.checking = true;
        Run::new(self, ctx).checking();
    }
}
