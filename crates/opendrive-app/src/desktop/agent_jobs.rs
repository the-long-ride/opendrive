//! Background reads and writes for agent configuration files.

use super::ControlCenterApp;
use crate::runtime::agents::{self, Agent, AgentStatus, Change, AGENTS};
use eframe::egui::{Context, Id};
use std::sync::mpsc::{self, Receiver, TryRecvError};

pub(super) type AgentRows = Vec<(Agent, Result<AgentStatus, String>)>;
pub(super) type AgentChange = (&'static str, Receiver<Result<(), String>>);

pub(super) fn integrations_id() -> Id {
    Id::unique("agent_integrations")
}

pub(super) fn scan_agents(ctx: &Context) {
    let id = integrations_id();
    let scanning = id.with("scanning");
    if ctx
        .data(|data| data.get_temp::<bool>(scanning))
        .unwrap_or(false)
    {
        return;
    }
    ctx.data_mut(|data| data.insert_temp(scanning, true));
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let rows: AgentRows = AGENTS
            .iter()
            .map(|&agent| {
                (
                    agent,
                    agents::status(agent).map_err(|error| format!("{error:#}")),
                )
            })
            .collect();
        ctx.data_mut(|data| {
            data.remove::<bool>(scanning);
            data.insert_temp(id, rows);
        });
        ctx.request_repaint();
    });
}

impl ControlCenterApp {
    pub(super) fn start_agent_change(&mut self, agent: Agent, change: Change) {
        self.spawn_agent_change(agent.name, Box::new(move || agents::apply(agent, change)));
    }

    fn spawn_agent_change(
        &mut self,
        name: &'static str,
        work: Box<dyn FnOnce() -> anyhow::Result<()> + Send>,
    ) {
        if self.agent_change.is_some() {
            return;
        }
        let ctx = self.repaint_ctx.clone();
        if let Some(ctx) = &ctx {
            ctx.data_mut(|data| data.insert_temp(integrations_id().with("updating"), true));
        }
        let (tx, rx) = mpsc::channel();
        self.agent_change = Some((name, rx));
        std::thread::spawn(move || {
            let _ = tx.send(work().map_err(|error| format!("{error:#}")));
            if let Some(ctx) = ctx {
                ctx.request_repaint();
            }
        });
    }

    pub(super) fn poll_agent_change(&mut self, ctx: &Context) {
        let Some((agent, rx)) = &self.agent_change else {
            return;
        };
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("Agent setup worker exited".into()),
        };
        let agent = *agent;
        self.agent_change = None;
        let id = integrations_id();
        ctx.data_mut(|data| {
            data.remove::<bool>(id.with("updating"));
            data.remove::<AgentRows>(id);
        });
        match result {
            Ok(()) => self.set_ok(format!("{agent} integration updated")),
            Err(error) => self.set_err(format!("{agent}: {error}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::bridge::Bridge;
    use opendrive_core::Settings;
    use std::time::{Duration, Instant};

    #[test]
    fn scans_off_thread_and_publishes_the_complete_agent_list() {
        let ctx = Context::default();
        let id = integrations_id();
        ctx.data_mut(|data| data.insert_temp(id.with("scanning"), true));
        scan_agents(&ctx);
        assert!(ctx.data(|data| data.get_temp::<AgentRows>(id)).is_none());
        ctx.data_mut(|data| data.remove::<bool>(id.with("scanning")));
        scan_agents(&ctx);
        let start = Instant::now();
        while ctx.data(|data| data.get_temp::<AgentRows>(id)).is_none() {
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "agent scan timed out"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(
            ctx.data(|data| data.get_temp::<AgentRows>(id))
                .unwrap()
                .len(),
            AGENTS.len()
        );
    }

    #[test]
    fn agent_job_serializes_changes_and_invalidates_the_cache_on_completion() {
        let ctx = Context::default();
        let id = integrations_id();
        let (bridge, _) = Bridge::new(Settings::default());
        let mut app = ControlCenterApp::new(bridge);
        app.repaint_ctx = Some(ctx.clone());
        app.poll_agent_change(&ctx);
        for fail in [false, true] {
            ctx.data_mut(|data| data.insert_temp(id, AgentRows::new()));
            let (release, wait) = mpsc::channel();
            app.spawn_agent_change(
                "Fixture",
                Box::new(move || {
                    wait.recv()?;
                    anyhow::ensure!(!fail, "fixture error");
                    Ok(())
                }),
            );
            app.spawn_agent_change(
                "Duplicate",
                Box::new(|| panic!("second job must be ignored")),
            );
            app.poll_agent_change(&ctx);
            assert!(app.agent_change.is_some());
            assert_eq!(
                ctx.data(|data| data.get_temp::<bool>(id.with("updating"))),
                Some(true)
            );
            release.send(()).unwrap();
            let start = Instant::now();
            while app.agent_change.is_some() {
                assert!(
                    start.elapsed() < Duration::from_secs(5),
                    "agent change timed out"
                );
                app.poll_agent_change(&ctx);
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(ctx.data(|data| data.get_temp::<AgentRows>(id)).is_none());
            assert!(ctx
                .data(|data| data.get_temp::<bool>(id.with("updating")))
                .is_none());
        }
    }
}
